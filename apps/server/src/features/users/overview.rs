use serde::Serialize;
use sqlx::sqlite::SqliteRow;
use sqlx::{Row, Sqlite};
use time::{Duration, OffsetDateTime};
use utoipa::ToSchema;

use crate::domain::time::Timestamp;
use crate::features::folders::visibility::folder_hidden_sql;
use crate::features::reverse_shares::model::reverse_share_active_sql;
use crate::features::shares::share_active_sql;

use super::error::UserError;
use super::model::UserId;

/// How far back "recent" counts look and how far ahead "expiring soon" looks.
pub const OVERVIEW_WINDOW: Duration = Duration::days(7);

/// The caller's dashboard counters. Every count is the caller's own data only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OverviewResponse {
    /// Files in My Files, excluding received files and files inside a folder that is being deleted.
    #[schema(example = 128)]
    pub file_count: u64,
    /// Files in My Files created within the last 7 days.
    #[schema(example = 6)]
    pub files_added_last_7_days: u64,
    /// Folders in My Files, excluding folders that are being deleted.
    #[schema(example = 14)]
    pub folder_count: u64,
    /// Shares whose `state` is `active`, the same state `GET /api/v1/shares` reports.
    #[schema(example = 3)]
    pub active_shares: u64,
    /// Active shares that expire within the next 7 days (inclusive).
    #[schema(example = 1)]
    pub shares_expiring_soon: u64,
    /// The download counts of all the caller's shares, summed.
    #[schema(example = 42)]
    pub share_downloads: u64,
    /// The view counts of all the caller's shares, summed.
    #[schema(example = 97)]
    pub share_views: u64,
    /// Receive links whose `state` is `active`.
    #[schema(example = 2)]
    pub active_receive_links: u64,
    /// Files received through the caller's receive links that still exist.
    #[schema(example = 9)]
    pub received_files: u64,
    /// Received files that arrived within the last 7 days.
    #[schema(example = 4)]
    pub received_last_7_days: u64,
}

// One statement, so every counter is read from the same snapshot. Each CTE is
// owner-scoped and driven by an `owner_id` index; `?1` is the owner, `?2` the
// start of the recent window, `?3` now and `?4` the end of the expiry window.
pub(crate) const OVERVIEW: &str = concat!(
    "WITH mine AS (SELECT COUNT(*) AS file_count, \
        COALESCE(SUM(f.created_at >= ?2), 0) AS files_recent \
        FROM files f WHERE f.owner_id = ?1 AND NOT ",
    folder_hidden_sql!("f.folder_id", "f.owner_id"),
    "), dirs AS (SELECT COUNT(*) AS folder_count FROM folders d WHERE d.owner_id = ?1 AND NOT ",
    folder_hidden_sql!("d.id", "d.owner_id"),
    "), links AS (SELECT COALESCE(SUM(a.active), 0) AS active_shares, \
        COALESCE(SUM(a.active AND a.expires_at IS NOT NULL AND a.expires_at <= ?4), 0) AS expiring, \
        COALESCE(SUM(a.download_count), 0) AS downloads, \
        COALESCE(SUM(a.view_count), 0) AS views \
        FROM (SELECT s.expires_at, s.download_count, s.view_count, ",
    share_active_sql!("s", "?3"),
    " AS active FROM shares s WHERE s.owner_id = ?1) a), \
     inbox AS (SELECT COUNT(*) AS active_links FROM reverse_shares rs \
        WHERE rs.owner_id = ?1 AND ",
    reverse_share_active_sql!("rs", "?3"),
    "), received AS (SELECT COUNT(*) AS received, \
        COALESCE(SUM(r.received_at >= ?2), 0) AS received_recent \
        FROM received_files r JOIN storage_objects o ON o.id = r.storage_object_id \
        JOIN reverse_shares rs ON rs.id = r.reverse_share_id \
        WHERE r.owner_id = ?1 AND o.state = 'active' \
          AND (rs.suspended_reason IS NULL OR rs.suspended_reason <> 'deleting')) \
     SELECT mine.file_count, mine.files_recent, dirs.folder_count, links.active_shares, \
        links.expiring, links.downloads, links.views, inbox.active_links, \
        received.received, received.received_recent \
     FROM mine, dirs, links, inbox, received"
);

pub async fn load<'e, E>(
    executor: E,
    owner: UserId,
    now: OffsetDateTime,
) -> Result<OverviewResponse, UserError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let since = Timestamp::try_from(now - OVERVIEW_WINDOW).map_err(UserError::Time)?;
    let at = Timestamp::try_from(now).map_err(UserError::Time)?;
    let soon = Timestamp::try_from(now + OVERVIEW_WINDOW).map_err(UserError::Time)?;
    let row = sqlx::query(OVERVIEW)
        .bind(owner.to_string())
        .bind(since.to_string())
        .bind(at.to_string())
        .bind(soon.to_string())
        .fetch_one(executor)
        .await?;
    Ok(OverviewResponse {
        file_count: count(&row, "file_count")?,
        files_added_last_7_days: count(&row, "files_recent")?,
        folder_count: count(&row, "folder_count")?,
        active_shares: count(&row, "active_shares")?,
        shares_expiring_soon: count(&row, "expiring")?,
        share_downloads: count(&row, "downloads")?,
        share_views: count(&row, "views")?,
        active_receive_links: count(&row, "active_links")?,
        received_files: count(&row, "received")?,
        received_last_7_days: count(&row, "received_recent")?,
    })
}

fn count(row: &SqliteRow, column: &'static str) -> Result<u64, UserError> {
    let value: i64 = row
        .try_get(column)
        .map_err(|_| UserError::RepositoryInvariant { column })?;
    u64::try_from(value).map_err(|_| UserError::RepositoryInvariant { column })
}
