//! Anonymous uploads that never start. A reverse-share transfer reserves room
//! on its link and on the owner's quota for every file it declares; files
//! that have not received a byte while the uploader stayed silent for
//! `UNSTARTED_ITEM_TIMEOUT` give that room back, so one visitor declaring a
//! large file cannot hold a receive link for long. A direct-to-S3 file that
//! already has parts is given up only after `IDLE_ITEM_TIMEOUT` of silence
//! (the uploader then starts over); a tus file with bytes is never ended here.

use std::time::Duration;

use crate::features::audit::actions::TransferScope;

use super::super::cancel::{self, Ending, Expired};
use super::super::error::TransferError;
use super::super::model::{SessionItemId, TransferSessionId};
use super::super::repo;
use super::{before, ReapReport, ReaperContext, PAGE_SIZE, PASS_LIMIT};

/// How long an anonymous upload session may stay silent before its
/// direct-to-S3 files are given up, parts sent or not.
pub const IDLE_ITEM_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// How long an anonymous upload session may stay silent before the files it
/// has not sent a byte of (and is not sending one of) are given up.
pub const UNSTARTED_ITEM_TIMEOUT: Duration = Duration::from_secs(5 * 60);

const IDLE_TRANSACTION: &str = "transfers.expire_idle_items";

pub(super) const IDLE_PAGE: &str = "SELECT ts.id
      FROM transfer_sessions ts
      JOIN reverse_share_upload_sessions s ON s.id = ts.reverse_share_upload_session_id
     WHERE ts.reverse_share_upload_session_id IS NOT NULL
       AND ts.state IN ('created','uploading','finalizing','failed')
       AND s.last_activity_at <= ?1
       AND NOT EXISTS (SELECT 1 FROM tus_uploads tu
                        WHERE tu.reverse_share_upload_session_id = s.id AND tu.updated_at > ?1
                        LIMIT 1)
       AND EXISTS (SELECT 1 FROM transfer_session_files t
                    WHERE t.transfer_session_id = ts.id AND t.state IN ('pending','uploading')
                    LIMIT 1)
       AND ts.id > ?2
     ORDER BY ts.id
     LIMIT ?3";

const STILL_IDLE: &str = "SELECT EXISTS(SELECT 1
      FROM transfer_sessions ts
      JOIN reverse_share_upload_sessions s ON s.id = ts.reverse_share_upload_session_id
     WHERE ts.id = ?1 AND s.last_activity_at <= ?2
       AND NOT EXISTS (SELECT 1 FROM tus_uploads tu
                        WHERE tu.reverse_share_upload_session_id = s.id AND tu.updated_at > ?2
                        LIMIT 1)
     LIMIT 1)";

/// Items to give up. `?2` is whether the session has also been silent for
/// `IDLE_ITEM_TIMEOUT`, `?3` the current time. Always: never started, a tus
/// upload with nothing written and no PATCH holding its lease, or an S3 item
/// with no part signed, uploaded or verified. After the long silence also an
/// S3 item that has parts.
const IDLE_ITEMS: &str = "SELECT DISTINCT t.id, t.ordinal
      FROM transfer_session_files t
      LEFT JOIN tus_uploads tu ON tu.transfer_session_file_id = t.id
      LEFT JOIN s3_multipart_uploads mu ON mu.transfer_session_file_id = t.id
     WHERE t.transfer_session_id = ?1
       AND (t.state = 'pending'
            OR (t.state = 'uploading'
                AND ((tu.id IS NOT NULL
                      AND tu.upload_offset = 0
                      AND tu.state IN ('created','in_progress')
                      AND (tu.lock_expires_at IS NULL OR tu.lock_expires_at <= ?3))
                     OR (tu.id IS NULL
                         AND NOT EXISTS (SELECT 1 FROM s3_multipart_parts p
                                          WHERE p.s3_multipart_upload_id = mu.id
                                            AND p.state IN ('signed','uploaded','verified')))
                     OR (tu.id IS NULL AND ?2))))
     ORDER BY t.ordinal
     LIMIT 2000";

pub(super) async fn expire_idle(
    context: &ReaperContext,
    report: &mut ReapReport,
) -> Result<bool, TransferError> {
    let cutoff = before(context.now()?, UNSTARTED_ITEM_TIMEOUT)?.to_string();
    let mut cursor = String::new();
    let mut seen = 0_u32;
    loop {
        if context.stopping() {
            return Ok(false);
        }
        let want = PAGE_SIZE.min(PASS_LIMIT - seen);
        let page: Vec<String> = {
            let mut connection = context.reader().await?;
            sqlx::query_scalar(IDLE_PAGE)
                .bind(&cutoff)
                .bind(&cursor)
                .bind(i64::from(want))
                .fetch_all(&mut *connection)
                .await?
        };
        let Some(last) = page.last().cloned() else {
            return Ok(false);
        };
        for id in &page {
            let Ok(id) = id.parse::<TransferSessionId>() else {
                report.errors += 1;
                continue;
            };
            match expire_session_items(context, id).await {
                Ok(ended) => report.items_idled += ended,
                Err(error) => {
                    report.errors += 1;
                    tracing::warn!(
                        error_kind = error.kind(),
                        "idle anonymous uploads could not be ended; the next pass retries them"
                    );
                }
            }
        }
        seen = seen.saturating_add(u32::try_from(page.len()).unwrap_or(u32::MAX));
        if seen >= PASS_LIMIT {
            return Ok(true);
        }
        if page.len() < usize::try_from(want).unwrap_or(usize::MAX) {
            return Ok(false);
        }
        cursor = last;
    }
}

/// Ends the idle items of one transfer, gives their share of the hold back
/// and closes the transfer when nothing else is left in it.
pub async fn expire_session_items(
    context: &ReaperContext,
    id: TransferSessionId,
) -> Result<u64, TransferError> {
    let now = context.now()?;
    let cutoff = before(now, UNSTARTED_ITEM_TIMEOUT)?;
    let long_cutoff = before(now, IDLE_ITEM_TIMEOUT)?;
    let ended = context
        .pools
        .write_tx(context.clock.as_ref(), IDLE_TRANSACTION, async |tx| {
            let Some(session) = repo::find_session_unowned(tx.executor(), id).await? else {
                return Ok(None);
            };
            if session.state.is_terminal() {
                return Ok(None);
            }
            let idle: bool = sqlx::query_scalar(STILL_IDLE)
                .bind(id.to_string())
                .bind(cutoff.to_string())
                .fetch_one(tx.executor())
                .await?;
            if !idle {
                return Ok(None);
            }
            let long_idle: bool = sqlx::query_scalar(STILL_IDLE)
                .bind(id.to_string())
                .bind(long_cutoff.to_string())
                .fetch_one(tx.executor())
                .await?;
            let ids: Vec<(String, i64)> = sqlx::query_as(IDLE_ITEMS)
                .bind(id.to_string())
                .bind(long_idle)
                .bind(now.to_string())
                .fetch_all(tx.executor())
                .await?;
            let mut items = Vec::with_capacity(ids.len());
            for (item, _ordinal) in ids {
                let item = item
                    .parse::<SessionItemId>()
                    .map_err(|_| TransferError::Invariant { what: "item_id" })?;
                if let Some(live) = repo::one_item(tx.executor(), id, item).await? {
                    items.push(live);
                }
            }
            if items.is_empty() {
                return Ok(None);
            }
            let ended = cancel::end_items(
                tx,
                context.clock.as_ref(),
                session.provider,
                &items,
                Ending::Expired,
                now,
            )
            .await?;
            let mut closed = false;
            let mut kept = 0;
            for item in &items {
                let share =
                    cancel::settle_expired_item(tx, &context.quota, (id, session.state), item, now)
                        .await?;
                closed |= share.session_closed;
                kept = share.completed_kept;
            }
            let owner = repo::session_owner(tx.executor(), id).await?;
            let item_ids: Vec<String> = items.iter().map(|item| item.id.to_string()).collect();
            Ok::<_, TransferError>(Some((
                session.provider,
                ended,
                item_ids,
                closed,
                kept,
                owner,
            )))
        })
        .await?;
    let Some((provider, ended, item_ids, closed, kept, owner)) = ended else {
        return Ok(0);
    };
    let session = id.to_string();
    for item in &item_ids {
        cancel::record_expired(
            &context.audit,
            &Expired {
                scope: TransferScope::Item,
                session: &session,
                item_id: Some(item),
                upload: None,
                provider: provider.as_str(),
                items_ended: 1,
                completed_items_kept: kept,
                session_closed: closed,
                owner: owner.as_deref(),
            },
            now,
        );
    }
    Ok(ended)
}
