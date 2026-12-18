//! Shares that expired with "delete files on expiry" on: their files and
//! folders leave My Files. An item that another share still offers (one that
//! has not expired) is kept. While the owner's account is deactivated nothing
//! is deleted; that waits for a reactivation. Run by the transfer reaper.

use sqlx::sqlite::SqliteRow;
use sqlx::Row;

use crate::domain::clock::Clock;
use crate::domain::time::Timestamp;
use crate::features::audit::actions;
use crate::features::audit::model::{Actor, AuditEvent, Outcome, Target, TargetType};
use crate::features::audit::service::AuditService;
use crate::features::files::delete::{remove_files_in_tx, DoomedFile, DELETE_BATCH_ROWS};
use crate::features::folders::visibility::folder_hidden_sql;
use crate::features::folders::{claim_folder_deletion_in_tx, ClaimOutcome, FolderId};
use crate::features::users::model::UserId;
use crate::infra::db::{DbPools, WriteTx};
use crate::storage::lifecycle::DeletionReason;

use super::error::ShareError;

/// Shares one pass handles before it asks for a continuation.
const SHARES_PER_PASS: i64 = 50;

pub(crate) const DUE: &str = "SELECT id, owner_id FROM shares
     WHERE delete_on_expiry = 1 AND expiry_cleaned_at IS NULL
       AND expires_at IS NOT NULL AND expires_at <= ?1
       AND EXISTS (SELECT 1 FROM users u WHERE u.id = shares.owner_id AND u.is_active = 1)
     ORDER BY expires_at, id
     LIMIT ?2";

/// Another share of the same owner that has not expired. `o` is the share,
/// `?1` the expired share, `?2` the owner, `?3` now.
macro_rules! other_live_share {
    () => {
        "o.id <> ?1 AND o.owner_id = ?2 AND (o.expires_at IS NULL OR o.expires_at > ?3)"
    };
}

/// Folders another live share offers, with everything below them.
macro_rules! kept_tree {
    () => {
        concat!(
            "kept(id, level) AS ( \
               SELECT j.folder_id, 0 FROM share_items j JOIN shares o ON o.id = j.share_id \
                WHERE j.folder_id IS NOT NULL AND ",
            other_live_share!(),
            " UNION ALL \
               SELECT c.id, kept.level + 1 FROM folders c JOIN kept ON c.parent_id = kept.id \
                WHERE c.owner_id = ?2 AND kept.level < 64)"
        )
    };
}

const DOOMED_FILES: &str = concat!(
    "WITH RECURSIVE ",
    kept_tree!(),
    " SELECT f.id, f.storage_object_id, f.size_bytes \
       FROM share_items i JOIN files f ON f.id = i.file_id \
      WHERE i.share_id = ?1 AND f.owner_id = ?2 AND NOT ",
    folder_hidden_sql!("f.folder_id", "f.owner_id"),
    " AND NOT EXISTS (SELECT 1 FROM share_items j JOIN shares o ON o.id = j.share_id \
                      WHERE j.file_id = f.id AND ",
    other_live_share!(),
    ") AND (f.folder_id IS NULL OR f.folder_id NOT IN (SELECT id FROM kept)) \
      ORDER BY f.id LIMIT ?4"
);

/// Shared folders of the expired share that can go as a whole: neither the
/// folder nor anything below it is offered by another live share.
const DOOMED_FOLDERS: &str = concat!(
    "WITH RECURSIVE ",
    kept_tree!(),
    ", sub(root, id, level) AS ( \
        SELECT d.id, d.id, 0 FROM share_items i JOIN folders d ON d.id = i.folder_id \
         WHERE i.share_id = ?1 AND d.owner_id = ?2 AND d.deleting = 0 \
        UNION ALL \
        SELECT sub.root, c.id, sub.level + 1 FROM folders c JOIN sub ON c.parent_id = sub.id \
         WHERE c.owner_id = ?2 AND sub.level < 64) \
     SELECT sub.root AS id FROM sub WHERE sub.level = 0 \
       AND sub.root NOT IN (SELECT id FROM kept) \
       AND NOT EXISTS (SELECT 1 FROM sub inner_sub WHERE inner_sub.root = sub.root AND ( \
             inner_sub.id IN (SELECT j.folder_id FROM share_items j JOIN shares o ON o.id = j.share_id \
                               WHERE j.folder_id IS NOT NULL AND ",
    other_live_share!(),
    ") OR EXISTS (SELECT 1 FROM files x JOIN share_items j ON j.file_id = x.id \
                    JOIN shares o ON o.id = j.share_id \
                   WHERE x.folder_id = inner_sub.id AND x.owner_id = ?2 AND ",
    other_live_share!(),
    "))) ORDER BY sub.root"
);

const ITEMS_LEFT: &str = "SELECT COUNT(*) FROM share_items WHERE share_id = ?1";

const MARK_CLEANED: &str = "UPDATE shares SET expiry_cleaned_at = ?2 WHERE id = ?1";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ExpiryReport {
    pub shares: u64,
    pub files: u64,
    pub folders: u64,
    pub errors: u64,
    pub more: bool,
}

pub async fn run_pass(
    pools: &DbPools,
    clock: &dyn Clock,
    audit: &AuditService,
) -> Result<ExpiryReport, ShareError> {
    let now = Timestamp::try_from(clock.now())?;
    let due: Vec<(String, String)> = sqlx::query_as(DUE)
        .bind(now.to_string())
        .bind(SHARES_PER_PASS)
        .fetch_all(pools.reader().executor())
        .await?;
    let mut report = ExpiryReport {
        more: i64::try_from(due.len()).is_ok_and(|count| count == SHARES_PER_PASS),
        ..ExpiryReport::default()
    };
    for (share, owner) in due {
        let Ok(owner) = owner.parse::<UserId>() else {
            report.errors += 1;
            continue;
        };
        let cleaned = pools
            .write_tx(clock, "shares.expiry_delete", async |tx| {
                clean_share(tx, clock, audit, &share, owner, now).await
            })
            .await;
        match cleaned {
            Ok((files, folders)) => {
                report.shares += 1;
                report.files += files;
                report.folders += folders;
            }
            Err(error) => {
                report.errors += 1;
                tracing::warn!(
                    error_kind = error.kind(),
                    "the files of an expired share could not be deleted; the next pass retries"
                );
            }
        }
    }
    Ok(report)
}

async fn clean_share(
    tx: &mut WriteTx<'_>,
    clock: &dyn Clock,
    audit: &AuditService,
    share: &str,
    owner: UserId,
    now: Timestamp,
) -> Result<(u64, u64), ShareError> {
    let owner_text = owner.to_string();
    let batch = i64::try_from(DELETE_BATCH_ROWS).unwrap_or(i64::MAX);
    let mut files = 0;
    loop {
        let rows = sqlx::query(DOOMED_FILES)
            .bind(share)
            .bind(&owner_text)
            .bind(now.to_string())
            .bind(batch)
            .fetch_all(tx.executor())
            .await?;
        let doomed = rows
            .iter()
            .map(|row: &SqliteRow| DoomedFile::from_row(row))
            .collect::<Result<Vec<_>, _>>()?;
        let removal =
            remove_files_in_tx(tx, clock, owner, &doomed, DeletionReason::FileDeleted, now).await?;
        files += removal.files;
        if doomed.len() < DELETE_BATCH_ROWS {
            break;
        }
    }
    let roots = sqlx::query(DOOMED_FOLDERS)
        .bind(share)
        .bind(&owner_text)
        .bind(now.to_string())
        .fetch_all(tx.executor())
        .await?;
    let mut folders = 0;
    for row in &roots {
        let id: String = row.try_get("id")?;
        let id = id
            .parse::<FolderId>()
            .map_err(|_| ShareError::RepositoryInvariant {
                column: "folder_id",
            })?;
        if claim_folder_deletion_in_tx(tx, clock, owner, id, now).await? == ClaimOutcome::Claimed {
            folders += 1;
        }
    }
    // Claimed folders still sit in the share until their deletion job runs;
    // what is left beyond them was kept for another share.
    let left: i64 = sqlx::query_scalar(ITEMS_LEFT)
        .bind(share)
        .fetch_one(tx.executor())
        .await?;
    let kept = u64::try_from(left).unwrap_or(0).saturating_sub(folders);
    sqlx::query(MARK_CLEANED)
        .bind(share)
        .bind(now.to_string())
        .execute(tx.executor())
        .await?;
    let event = AuditEvent::new(
        actions::share_expired_files_deleted(files, folders, kept),
        Actor::system(),
        Outcome::Success,
        now,
    )
    .with_target(Target::new(TargetType::Share).id(share));
    audit.record_in_tx(tx, &event).await?;
    Ok((files, folders))
}
