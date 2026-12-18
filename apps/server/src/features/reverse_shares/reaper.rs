//! Periodic upkeep of receive links, run by the transfer reaper: upload
//! sessions past their expiry, received files past their retention, links
//! whose delete left a tombstone, and old ended upload sessions.

use std::collections::BTreeMap;

use crate::domain::bytes::ByteSize;
use crate::domain::clock::Clock;
use crate::domain::time::Timestamp;
use crate::features::quota::service::decrement_used;
use crate::features::users::model::UserId;
use crate::infra::db::{DbPools, WriteTx};
use crate::storage::lifecycle::{tombstone, DeletionReason, StorageObjectId};

use super::error::ReverseShareError;
use super::model::{ReverseShareId, DELETE_BATCH};
use super::repo;

/// Rows one transaction of a pass handles.
const BATCH: i64 = 200;
/// Rows one pass handles per step before it asks for a continuation.
const PASS_LIMIT: u64 = 1_000;
/// Ended upload sessions are kept this long for the owner's audit trail,
/// as long as the terminal transfers that refer to them.
pub const ENDED_SESSION_RETENTION: time::Duration = time::Duration::days(30);

pub(crate) const EXPIRE_SESSIONS: &str = "UPDATE reverse_share_upload_sessions
      SET state = 'expired', completed_at = COALESCE(completed_at, ?1)
    WHERE id IN (SELECT id FROM reverse_share_upload_sessions
                  WHERE state = 'active' AND expires_at <= ?1
                  ORDER BY expires_at
                  LIMIT ?2)
      AND state = 'active'";

pub(crate) const DUE_RECEIVED: &str = "SELECT id, owner_id, reverse_share_id, storage_object_id,
        size_bytes
      FROM received_files
     WHERE expires_at IS NOT NULL AND expires_at <= ?1
     ORDER BY expires_at, id
     LIMIT ?2";

pub(crate) const DELETING_LINKS: &str = "SELECT id, owner_id, suspended_at FROM reverse_shares
     WHERE suspended_reason = 'deleting'
       AND (suspended_at > ?1 OR (suspended_at = ?1 AND id > ?2))
     ORDER BY suspended_at, id
     LIMIT ?3";

pub(crate) const OLD_SESSIONS: &str = "SELECT s.id FROM reverse_share_upload_sessions s
     WHERE s.state <> 'active' AND s.expires_at <= ?1
       AND NOT EXISTS (SELECT 1 FROM transfer_sessions ts
                        WHERE ts.reverse_share_upload_session_id = s.id)
       AND NOT EXISTS (SELECT 1 FROM tus_uploads tu
                        WHERE tu.reverse_share_upload_session_id = s.id)
       AND NOT EXISTS (SELECT 1 FROM s3_multipart_uploads m
                        WHERE m.reverse_share_upload_session_id = s.id)
     ORDER BY s.expires_at
     LIMIT ?2";

const DETACH_RECEIVED: &str = "UPDATE received_files SET upload_session_id = NULL
    WHERE upload_session_id IN (SELECT value FROM json_each(?1))";

const DELETE_SESSIONS: &str = "DELETE FROM reverse_share_upload_sessions
    WHERE id IN (SELECT value FROM json_each(?1)) AND state <> 'active'";

const DELETE_RECEIVED_ROW: &str = "DELETE FROM received_files WHERE id = ?1 AND owner_id = ?2";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct LinkReapReport {
    pub sessions_expired: u64,
    pub sessions_removed: u64,
    pub received_expired: u64,
    pub links_purged: u64,
    pub errors: u64,
    pub more: bool,
}

/// A received file about to be removed, with what it is charged to.
pub struct Doomed {
    pub id: String,
    pub owner: UserId,
    pub link: String,
    pub object: StorageObjectId,
    pub size: i64,
}

/// Removes received files, tombstones their objects and takes them off
/// their owners' usage and their links' counters, in the caller's
/// transaction. Returns the files and bytes removed.
pub async fn remove_received(
    tx: &mut WriteTx<'_>,
    clock: &dyn Clock,
    rows: &[Doomed],
    reason: DeletionReason,
) -> Result<(u64, u64), ReverseShareError> {
    if rows.is_empty() {
        return Ok((0, 0));
    }
    let mut owners: BTreeMap<String, (UserId, ByteSize)> = BTreeMap::new();
    let mut links: BTreeMap<&str, (i64, i64)> = BTreeMap::new();
    let mut total = ByteSize::ZERO;
    for row in rows {
        let removed = sqlx::query(DELETE_RECEIVED_ROW)
            .bind(&row.id)
            .bind(row.owner.to_string())
            .execute(tx.executor())
            .await?
            .rows_affected();
        if removed != 1 {
            return Err(ReverseShareError::RepositoryInvariant {
                column: "received_files",
            });
        }
        let size =
            ByteSize::try_from(row.size).map_err(|_| ReverseShareError::RepositoryInvariant {
                column: "size_bytes",
            })?;
        let owner = owners
            .entry(row.owner.to_string())
            .or_insert((row.owner, ByteSize::ZERO));
        owner.1 = owner
            .1
            .checked_add(size)
            .ok_or(ReverseShareError::RepositoryInvariant { column: "size" })?;
        let link = links.entry(row.link.as_str()).or_insert((0, 0));
        link.0 += 1;
        link.1 = link.1.saturating_add(row.size);
        total = total
            .checked_add(size)
            .ok_or(ReverseShareError::RepositoryInvariant { column: "size" })?;
    }
    let objects: Vec<StorageObjectId> = rows.iter().map(|row| row.object).collect();
    tombstone(tx, clock, &objects, reason).await?;
    for (owner, bytes) in owners.into_values() {
        decrement_used(tx, owner, bytes).await?;
    }
    for (link, (files, bytes)) in links {
        repo::remove_received_counters(tx.executor(), link, files, bytes).await?;
    }
    Ok((u64::try_from(rows.len()).unwrap_or(u64::MAX), total.get()))
}

/// One batch of a link's received files, in the caller's transaction.
pub async fn remove_link_batch(
    tx: &mut WriteTx<'_>,
    clock: &dyn Clock,
    owner: UserId,
    id: ReverseShareId,
) -> Result<(u64, u64), ReverseShareError> {
    let limit = i64::try_from(DELETE_BATCH).unwrap_or(i64::MAX);
    let doomed = repo::doomed_received(tx.executor(), id, limit).await?;
    let link = id.to_string();
    let rows: Vec<Doomed> = doomed
        .into_iter()
        .map(|file| Doomed {
            id: file.id,
            owner,
            link: link.clone(),
            object: file.storage_object_id,
            size: file.size_bytes,
        })
        .collect();
    remove_received(tx, clock, &rows, DeletionReason::ReverseShareDeleted).await
}

/// One pass over every kind of upkeep. Each step works in small
/// transactions and stops after [`PASS_LIMIT`] rows, reporting `more`.
pub async fn run_pass(
    pools: &DbPools,
    clock: &dyn Clock,
) -> Result<LinkReapReport, ReverseShareError> {
    let mut report = LinkReapReport::default();
    let now = Timestamp::try_from(clock.now())?;
    expire_sessions(pools, clock, now, &mut report).await?;
    expire_received(pools, clock, now, &mut report).await?;
    purge_deleted_links(pools, clock, &mut report).await?;
    remove_old_sessions(pools, clock, now, &mut report).await?;
    Ok(report)
}

async fn expire_sessions(
    pools: &DbPools,
    clock: &dyn Clock,
    now: Timestamp,
    report: &mut LinkReapReport,
) -> Result<(), ReverseShareError> {
    loop {
        let expired = pools
            .write_tx(clock, "reverse_shares.expire_sessions", async |tx| {
                let result = sqlx::query(EXPIRE_SESSIONS)
                    .bind(now.to_string())
                    .bind(BATCH)
                    .execute(tx.executor())
                    .await?;
                Ok::<_, ReverseShareError>(result.rows_affected())
            })
            .await?;
        report.sessions_expired += expired;
        if expired < u64::try_from(BATCH).unwrap_or(u64::MAX) {
            return Ok(());
        }
        if report.sessions_expired >= PASS_LIMIT {
            report.more = true;
            return Ok(());
        }
    }
}

async fn expire_received(
    pools: &DbPools,
    clock: &dyn Clock,
    now: Timestamp,
    report: &mut LinkReapReport,
) -> Result<(), ReverseShareError> {
    loop {
        let removed = pools
            .write_tx(clock, "reverse_shares.expire_received", async |tx| {
                let rows: Vec<(String, String, String, String, i64)> = sqlx::query_as(DUE_RECEIVED)
                    .bind(now.to_string())
                    .bind(BATCH)
                    .fetch_all(tx.executor())
                    .await?;
                let mut doomed = Vec::with_capacity(rows.len());
                for (id, owner, link, object, size) in rows {
                    doomed.push(Doomed {
                        id,
                        owner: owner.parse().map_err(|_| {
                            ReverseShareError::RepositoryInvariant { column: "owner_id" }
                        })?,
                        link,
                        object: object.parse().map_err(|_| {
                            ReverseShareError::RepositoryInvariant {
                                column: "storage_object_id",
                            }
                        })?,
                        size,
                    });
                }
                remove_received(tx, clock, &doomed, DeletionReason::ReceivedRetentionExpired).await
            })
            .await?;
        report.received_expired += removed.0;
        if removed.0 < u64::try_from(BATCH).unwrap_or(u64::MAX) {
            return Ok(());
        }
        if report.received_expired >= PASS_LIMIT {
            report.more = true;
            return Ok(());
        }
    }
}

/// Finishes links whose delete was interrupted and purges every deleted
/// link that nothing refers to any more.
async fn purge_deleted_links(
    pools: &DbPools,
    clock: &dyn Clock,
    report: &mut LinkReapReport,
) -> Result<(), ReverseShareError> {
    let mut cursor = (String::new(), String::new());
    let mut seen = 0_u64;
    loop {
        let page: Vec<(String, String, String)> = sqlx::query_as(DELETING_LINKS)
            .bind(&cursor.0)
            .bind(&cursor.1)
            .bind(BATCH)
            .fetch_all(pools.reader().executor())
            .await?;
        let Some(last) = page.last() else {
            return Ok(());
        };
        cursor = (last.2.clone(), last.0.clone());
        for (id, owner, _) in &page {
            let (Ok(id), Ok(owner)) = (id.parse::<ReverseShareId>(), owner.parse::<UserId>())
            else {
                continue;
            };
            match purge_link(pools, clock, owner, id).await {
                Ok(true) => report.links_purged += 1,
                Ok(false) => {}
                Err(error) => {
                    report.errors += 1;
                    tracing::warn!(
                        error_kind = error.kind(),
                        "a deleted receive link could not be purged; the next pass retries it"
                    );
                }
            }
        }
        seen += u64::try_from(page.len()).unwrap_or(u64::MAX);
        if page.len() < usize::try_from(BATCH).unwrap_or(usize::MAX) {
            return Ok(());
        }
        if seen >= PASS_LIMIT {
            report.more = true;
            return Ok(());
        }
    }
}

/// Removes what a deleted link still holds, then the link itself unless
/// transfer history refers to it.
pub async fn purge_link(
    pools: &DbPools,
    clock: &dyn Clock,
    owner: UserId,
    id: ReverseShareId,
) -> Result<bool, ReverseShareError> {
    loop {
        let removed = pools
            .write_tx(clock, "reverse_shares.purge_files", async |tx| {
                remove_link_batch(tx, clock, owner, id).await
            })
            .await?;
        if removed.0 < DELETE_BATCH as u64 {
            break;
        }
    }
    pools
        .write_tx(clock, "reverse_shares.purge_link", async |tx| {
            repo::purge_if_unreferenced(tx.executor(), owner, id).await
        })
        .await
}

async fn remove_old_sessions(
    pools: &DbPools,
    clock: &dyn Clock,
    now: Timestamp,
    report: &mut LinkReapReport,
) -> Result<(), ReverseShareError> {
    let cutoff = now
        .get()
        .checked_sub(ENDED_SESSION_RETENTION)
        .and_then(|at| Timestamp::try_from(at).ok())
        .ok_or(ReverseShareError::RepositoryInvariant { column: "at" })?;
    loop {
        let removed = pools
            .write_tx(clock, "reverse_shares.remove_sessions", async |tx| {
                let ids: Vec<String> = sqlx::query_scalar(OLD_SESSIONS)
                    .bind(cutoff.to_string())
                    .bind(BATCH)
                    .fetch_all(tx.executor())
                    .await?;
                if ids.is_empty() {
                    return Ok::<_, ReverseShareError>(0);
                }
                let list = serde_json::Value::from(ids).to_string();
                sqlx::query(DETACH_RECEIVED)
                    .bind(&list)
                    .execute(tx.executor())
                    .await?;
                let deleted = sqlx::query(DELETE_SESSIONS)
                    .bind(&list)
                    .execute(tx.executor())
                    .await?
                    .rows_affected();
                Ok(deleted)
            })
            .await?;
        report.sessions_removed += removed;
        if removed < u64::try_from(BATCH).unwrap_or(u64::MAX) {
            return Ok(());
        }
        if report.sessions_removed >= PASS_LIMIT {
            report.more = true;
            return Ok(());
        }
    }
}
