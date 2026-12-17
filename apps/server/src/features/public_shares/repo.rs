use std::str::FromStr;

use sqlx::sqlite::SqliteRow;
use sqlx::{Row, Sqlite};

use crate::domain::time::Timestamp;
use crate::features::downloads::walk::{SUBTREE_FILES, SUBTREE_FOLDERS};
use crate::features::folders::visibility::folder_hidden_sql;

use super::error::PublicShareError;
use super::model::{ChainLink, PublicShareEntry, PublicShareEntryKind, ShareRow};

const FIND_BY_ALIAS: &str = concat!(
    "SELECT s.id, s.owner_id, s.public_id, s.alias, s.name, s.description, s.password_hash, \
     s.created_at, s.expires_at, s.max_views, s.max_downloads, s.view_count, s.download_count, s.is_active, \
     s.suspended_at IS NOT NULL AS suspended, s.show_owner, s.notify_downloads, \
     u.is_active AS owner_active, \
     CASE WHEN trim(u.first_name || ' ' || u.last_name) = '' THEN u.username \
          ELSE trim(u.first_name || ' ' || u.last_name) END AS owner_name, \
     (SELECT COUNT(*) FROM share_items i JOIN files f ON f.id = i.file_id \
        JOIN storage_objects o ON o.id = f.storage_object_id \
       WHERE i.share_id = s.id AND f.owner_id = s.owner_id AND o.state = 'active' AND NOT ",
    folder_hidden_sql!("f.folder_id", "f.owner_id"),
    ") + (SELECT COUNT(*) FROM share_items i JOIN folders d ON d.id = i.folder_id \
       WHERE i.share_id = s.id AND d.owner_id = s.owner_id AND NOT ",
    folder_hidden_sql!("d.id", "d.owner_id"),
    ") AS item_count \
     FROM shares s JOIN users u ON u.id = s.owner_id WHERE s.alias = ?1"
);

const LIVE_GRANT: &str = "SELECT id FROM share_grants \
    WHERE token_hash = ?1 AND share_id = ?2 AND revoked_at IS NULL AND expires_at > ?3";

const PASSWORD_FAILURES: &str = "SELECT COUNT(*) AS failures, MIN(at) AS oldest \
    FROM share_access_events WHERE share_id = ?1 AND kind = 'password_fail' AND at > ?2";

const PASSWORD_FAILURES_FROM: &str = "SELECT COUNT(*) AS failures, MIN(at) AS oldest \
    FROM share_access_events \
    WHERE share_id = ?1 AND kind = 'password_fail' AND ip = ?2 AND at > ?3";

const NEWEST_PASSWORD_FAILURE: &str = "SELECT MAX(at) FROM share_access_events \
    WHERE share_id = ?1 AND kind = 'password_fail'";

const DELETE_EVENT: &str = "DELETE FROM share_access_events WHERE id = ?1 AND share_id = ?2";

// The grant is only written while the share still holds the password that was
// verified and is still open and within its limits, all in the same statement.
const INSERT_GRANT: &str = "INSERT INTO share_grants \
    (id, share_id, token_hash, created_at, expires_at, ip, user_agent) \
    SELECT ?1, s.id, ?2, ?3, ?4, ?5, ?6 FROM shares s \
     WHERE s.id = ?7 AND s.is_active = 1 AND s.suspended_at IS NULL \
       AND (s.expires_at IS NULL OR s.expires_at > ?3) \
       AND s.password_hash IS ?8 \
       AND (s.max_views IS NULL OR s.view_count < s.max_views) \
       AND (s.max_downloads IS NULL OR s.download_count < s.max_downloads)";

const CAP_GRANTS: &str = "UPDATE share_grants SET revoked_at = ?3 WHERE id IN ( \
    SELECT id FROM share_grants \
     WHERE share_id = ?1 AND ip IS ?2 AND revoked_at IS NULL AND expires_at > ?3 \
     ORDER BY created_at DESC, id DESC LIMIT -1 OFFSET ?4)";

const INSERT_EVENT: &str = "INSERT INTO share_access_events \
    (id, share_id, at, kind, counted_as, grant_id, file_id, ip, user_agent, request_id) \
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)";

const VIEW_COUNTED_SINCE: &str = "SELECT EXISTS (SELECT 1 FROM share_access_events \
    WHERE share_id = ?1 AND grant_id = ?2 AND counted_as = 'view' AND at > ?3)";

const COUNT_VIEW: &str = "UPDATE shares SET view_count = view_count + 1, last_accessed_at = ?2 \
    WHERE id = ?1 AND (max_views IS NULL OR view_count < max_views)";

const PAIR_COUNTED: &str = "SELECT EXISTS (SELECT 1 FROM share_access_events \
    WHERE share_id = ?1 AND grant_id = ?2 AND file_id = ?3 AND counted_as = 'download')";

const COUNT_DOWNLOAD: &str = "UPDATE shares SET download_count = download_count + 1, \
    last_accessed_at = ?2 \
    WHERE id = ?1 AND (max_downloads IS NULL OR download_count < max_downloads)";

const ROOT_ITEMS: &str = concat!(
    "SELECT 'file' AS kind, f.id AS id, f.name AS name, f.size_bytes AS size_bytes, \
     f.mime_type AS mime_type, f.description AS description, f.created_at AS created_at, \
     f.updated_at AS updated_at, i.added_at AS added_at, i.id AS item_id \
     FROM share_items i JOIN files f ON f.id = i.file_id \
     JOIN storage_objects o ON o.id = f.storage_object_id \
     WHERE i.share_id = ?1 AND f.owner_id = ?2 AND o.state = 'active' AND NOT ",
    folder_hidden_sql!("f.folder_id", "f.owner_id"),
    " UNION ALL \
     SELECT 'folder' AS kind, d.id AS id, d.name AS name, NULL AS size_bytes, \
     NULL AS mime_type, d.description AS description, d.created_at AS created_at, \
     d.updated_at AS updated_at, i.added_at AS added_at, i.id AS item_id \
     FROM share_items i JOIN folders d ON d.id = i.folder_id \
     WHERE i.share_id = ?1 AND d.owner_id = ?2 AND NOT ",
    folder_hidden_sql!("d.id", "d.owner_id"),
    " ORDER BY added_at, item_id"
);

// From one folder up to the owner's root, nearest first, bounded by the
// maximum nesting depth. `shared` marks a folder that is a root item of the
// share.
const CHAIN: &str = "WITH RECURSIVE up(id, parent_id, name, deleting, level) AS ( \
    SELECT a.id, a.parent_id, a.name, a.deleting, 0 FROM folders a \
     WHERE a.id = ?2 AND a.owner_id = ?1 \
    UNION ALL \
    SELECT p.id, p.parent_id, p.name, p.deleting, up.level + 1 FROM folders p \
      JOIN up ON p.id = up.parent_id WHERE p.owner_id = ?1 AND up.level < 64) \
    SELECT up.id AS id, up.name AS name, up.deleting AS deleting, \
     EXISTS (SELECT 1 FROM share_items i WHERE i.share_id = ?3 AND i.folder_id = up.id) AS shared \
    FROM up ORDER BY up.level";

const FILE_PLACEMENT: &str = "SELECT f.folder_id AS folder_id, \
     EXISTS (SELECT 1 FROM share_items i WHERE i.share_id = ?3 AND i.file_id = f.id) AS direct \
     FROM files f JOIN storage_objects o ON o.id = f.storage_object_id \
     WHERE f.id = ?2 AND f.owner_id = ?1 AND o.state = 'active'";

const CHILD_FOLDERS: &str = "SELECT 'folder' AS kind, id, name, NULL AS size_bytes, \
     NULL AS mime_type, description, created_at, updated_at FROM folders \
     WHERE owner_id = ?1 AND parent_id = ?2 AND deleting = 0 \
     ORDER BY name_normalized, id LIMIT ?3";

const CHILD_FILES: &str = "SELECT 'file' AS kind, f.id AS id, f.name AS name, \
     f.size_bytes AS size_bytes, f.mime_type AS mime_type, f.description AS description, \
     f.created_at AS created_at, f.updated_at AS updated_at \
     FROM files f JOIN storage_objects o ON o.id = f.storage_object_id \
     WHERE f.owner_id = ?1 AND f.folder_id = ?2 AND o.state = 'active' \
     ORDER BY f.name_normalized, f.id LIMIT ?3";

const FILE_SOURCE: &str = "SELECT f.id AS id, f.folder_id AS folder_id, f.name AS name, \
     o.size_bytes AS size_bytes, o.object_key AS object_key, o.provider AS provider \
     FROM files f JOIN storage_objects o ON o.id = f.storage_object_id \
     WHERE f.id = ?2 AND f.owner_id = ?1 AND o.state = 'active'";

const COUNTED_FILES: &str = "SELECT DISTINCT file_id FROM share_access_events \
    WHERE share_id = ?1 AND grant_id = ?2 AND counted_as = 'download' AND file_id IS NOT NULL";

const COUNT_DOWNLOADS: &str = "UPDATE shares SET download_count = download_count + ?2, \
    last_accessed_at = ?3 \
    WHERE id = ?1 AND (max_downloads IS NULL OR download_count + ?2 <= max_downloads)";

pub struct NewGrant<'a> {
    pub id: &'a str,
    pub share: &'a str,
    pub token_hash: &'a str,
    pub at: Timestamp,
    pub expires_at: Timestamp,
    pub ip: Option<&'a str>,
    pub user_agent: Option<&'a str>,
    pub password_hash: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    View,
    PasswordOk,
    PasswordFail,
    DownloadSingle,
    DownloadSelected,
    DownloadAll,
}

impl EventKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::View => "view",
            Self::PasswordOk => "password_ok",
            Self::PasswordFail => "password_fail",
            Self::DownloadSingle => "download_single",
            Self::DownloadSelected => "download_selected",
            Self::DownloadAll => "download_all",
        }
    }

    const fn counted_as(self) -> &'static str {
        match self {
            Self::View => "view",
            Self::DownloadSingle | Self::DownloadSelected | Self::DownloadAll => "download",
            Self::PasswordOk | Self::PasswordFail => "none",
        }
    }
}

pub struct NewEvent<'a> {
    pub id: &'a str,
    pub share: &'a str,
    pub at: Timestamp,
    pub kind: EventKind,
    pub grant: Option<&'a str>,
    pub file: Option<&'a str>,
    pub ip: Option<&'a str>,
    pub user_agent: Option<&'a str>,
    pub request_id: Option<&'a str>,
}

/// One stored file as an archive reads it.
pub struct FileSource {
    pub id: String,
    pub folder: Option<String>,
    pub name: String,
    pub size: u64,
    pub object_key: String,
    pub provider: String,
}

/// One folder below an archived folder.
pub struct SubFolder {
    pub id: String,
    pub parent: String,
    pub name: String,
}

pub struct FilePlacement {
    pub folder: Option<String>,
    pub direct: bool,
}

pub async fn find_by_alias<'e, E>(
    executor: E,
    alias: &str,
) -> Result<Option<ShareRow>, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query(FIND_BY_ALIAS)
        .bind(alias)
        .fetch_optional(executor)
        .await?;
    row.as_ref().map(share_from).transpose()
}

pub async fn live_grant<'e, E>(
    executor: E,
    share: &str,
    token_hash: &str,
    now: Timestamp,
) -> Result<Option<String>, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    Ok(sqlx::query_scalar(LIVE_GRANT)
        .bind(token_hash)
        .bind(share)
        .bind(now.to_string())
        .fetch_optional(executor)
        .await?)
}

/// Failed password attempts since `since` and the oldest of them.
pub async fn password_failures<'e, E>(
    executor: E,
    share: &str,
    since: Timestamp,
) -> Result<(i64, Option<Timestamp>), PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query(PASSWORD_FAILURES)
        .bind(share)
        .bind(since.to_string())
        .fetch_one(executor)
        .await?;
    Ok((column(&row, "failures")?, optional_parsed(&row, "oldest")?))
}

/// Failed password attempts on one share from one client address.
pub async fn password_failures_from<'e, E>(
    executor: E,
    share: &str,
    ip: &str,
    since: Timestamp,
) -> Result<(i64, Option<Timestamp>), PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query(PASSWORD_FAILURES_FROM)
        .bind(share)
        .bind(ip)
        .bind(since.to_string())
        .fetch_one(executor)
        .await?;
    Ok((column(&row, "failures")?, optional_parsed(&row, "oldest")?))
}

/// The most recent failed (or still pending) password attempt on a share.
pub async fn newest_password_failure<'e, E>(
    executor: E,
    share: &str,
) -> Result<Option<Timestamp>, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let newest: Option<String> = sqlx::query_scalar(NEWEST_PASSWORD_FAILURE)
        .bind(share)
        .fetch_one(executor)
        .await?;
    newest
        .map(|text| {
            text.parse()
                .map_err(|_| PublicShareError::RepositoryInvariant { column: "at" })
        })
        .transpose()
}

/// Withdraws a password attempt recorded before the check that it passed.
pub async fn delete_event<'e, E>(executor: E, share: &str, id: &str) -> Result<(), PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    sqlx::query(DELETE_EVENT)
        .bind(id)
        .bind(share)
        .execute(executor)
        .await?;
    Ok(())
}

/// `false` when the share changed in a way that forbids a new grant.
pub async fn insert_grant<'e, E>(
    executor: E,
    grant: &NewGrant<'_>,
) -> Result<bool, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query(INSERT_GRANT)
        .bind(grant.id)
        .bind(grant.token_hash)
        .bind(grant.at.to_string())
        .bind(grant.expires_at.to_string())
        .bind(grant.ip)
        .bind(grant.user_agent)
        .bind(grant.share)
        .bind(grant.password_hash)
        .execute(executor)
        .await?;
    Ok(result.rows_affected() == 1)
}

pub async fn cap_grants<'e, E>(
    executor: E,
    share: &str,
    ip: Option<&str>,
    now: Timestamp,
    keep: i64,
) -> Result<u64, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query(CAP_GRANTS)
        .bind(share)
        .bind(ip)
        .bind(now.to_string())
        .bind(keep)
        .execute(executor)
        .await?;
    Ok(result.rows_affected())
}

pub async fn insert_event<'e, E>(executor: E, event: &NewEvent<'_>) -> Result<(), PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    sqlx::query(INSERT_EVENT)
        .bind(event.id)
        .bind(event.share)
        .bind(event.at.to_string())
        .bind(event.kind.as_str())
        .bind(event.kind.counted_as())
        .bind(event.grant)
        .bind(event.file)
        .bind(event.ip)
        .bind(event.user_agent)
        .bind(event.request_id)
        .execute(executor)
        .await?;
    Ok(())
}

pub async fn view_counted_since<'e, E>(
    executor: E,
    share: &str,
    grant: &str,
    since: Timestamp,
) -> Result<bool, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let counted: i64 = sqlx::query_scalar(VIEW_COUNTED_SINCE)
        .bind(share)
        .bind(grant)
        .bind(since.to_string())
        .fetch_one(executor)
        .await?;
    Ok(counted != 0)
}

/// `false` when the view limit is already reached.
pub async fn count_view<'e, E>(
    executor: E,
    share: &str,
    now: Timestamp,
) -> Result<bool, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query(COUNT_VIEW)
        .bind(share)
        .bind(now.to_string())
        .execute(executor)
        .await?;
    Ok(result.rows_affected() == 1)
}

pub async fn pair_counted<'e, E>(
    executor: E,
    share: &str,
    grant: &str,
    file: &str,
) -> Result<bool, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let counted: i64 = sqlx::query_scalar(PAIR_COUNTED)
        .bind(share)
        .bind(grant)
        .bind(file)
        .fetch_one(executor)
        .await?;
    Ok(counted != 0)
}

// Every live file the share offers: its own files and everything below its
// folders. `?1` share, `?2` owner.
const CARD_TOTALS: &str = concat!(
    "WITH RECURSIVE tree(id, level) AS ( \
       SELECT d.id, 0 FROM share_items i JOIN folders d ON d.id = i.folder_id \
        WHERE i.share_id = ?1 AND d.owner_id = ?2 AND NOT ",
    folder_hidden_sql!("d.id", "d.owner_id"),
    " UNION ALL \
       SELECT c.id, tree.level + 1 FROM folders c JOIN tree ON c.parent_id = tree.id \
        WHERE c.owner_id = ?2 AND c.deleting = 0 AND tree.level < 64) \
     SELECT COUNT(*) AS files, COALESCE(SUM(f.size_bytes), 0) AS bytes, \
            CASE WHEN COUNT(*) = 1 AND NOT EXISTS (SELECT 1 FROM tree) THEN MAX(f.name) END AS single \
       FROM files f \
      WHERE f.owner_id = ?2 AND (f.folder_id IN (SELECT id FROM tree) \
            OR (f.id IN (SELECT file_id FROM share_items WHERE share_id = ?1 AND file_id IS NOT NULL) \
                AND NOT ",
    folder_hidden_sql!("f.folder_id", "f.owner_id"),
    "))"
);

pub struct CardTotals {
    pub files: u64,
    pub bytes: u64,
    /// The file's name when the share is that one file.
    pub single_file_name: Option<String>,
}

pub async fn card_totals<'e, E>(
    executor: E,
    share: &ShareRow,
) -> Result<CardTotals, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let (files, bytes, single): (i64, i64, Option<String>) = sqlx::query_as(CARD_TOTALS)
        .bind(&share.id)
        .bind(share.owner.to_string())
        .fetch_one(executor)
        .await?;
    Ok(CardTotals {
        files: u64::try_from(files).map_err(|_| invariant("files"))?,
        bytes: u64::try_from(bytes).map_err(|_| invariant("size_bytes"))?,
        single_file_name: single,
    })
}

const OWNER_NOTIFIED_AT: &str = "SELECT owner_notified_at FROM shares WHERE id = ?1";

const SET_OWNER_NOTIFIED: &str = "UPDATE shares SET owner_notified_at = ?2 WHERE id = ?1";

const DOWNLOADED_NAMES_SINCE: &str = "SELECT f.name FROM files f WHERE f.id IN ( \
    SELECT e.file_id FROM share_access_events e \
     WHERE e.share_id = ?1 AND e.counted_as = 'download' AND e.file_id IS NOT NULL \
       AND (?2 IS NULL OR e.at > ?2)) \
    ORDER BY f.name, f.id LIMIT ?3";

const DOWNLOAD_STATE: &str = "SELECT download_count, max_downloads FROM shares WHERE id = ?1";

/// When the owner was last mailed about downloads through the link.
pub async fn owner_notified_at<'e, E>(
    executor: E,
    share: &str,
) -> Result<Option<Timestamp>, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let at: Option<Option<String>> = sqlx::query_scalar(OWNER_NOTIFIED_AT)
        .bind(share)
        .fetch_optional(executor)
        .await?;
    at.flatten()
        .map(|text| text.parse().map_err(|_| invariant("owner_notified_at")))
        .transpose()
}

pub async fn set_owner_notified<'e, E>(
    executor: E,
    share: &str,
    at: Timestamp,
) -> Result<(), PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    sqlx::query(SET_OWNER_NOTIFIED)
        .bind(share)
        .bind(at.to_string())
        .execute(executor)
        .await?;
    Ok(())
}

/// Names of the files downloaded through the link after `since`, or ever.
pub async fn downloaded_names_since<'e, E>(
    executor: E,
    share: &str,
    since: Option<Timestamp>,
    limit: i64,
) -> Result<Vec<String>, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    Ok(sqlx::query_scalar(DOWNLOADED_NAMES_SINCE)
        .bind(share)
        .bind(since.map(|at| at.to_string()))
        .bind(limit)
        .fetch_all(executor)
        .await?)
}

/// The download count and limit as stored now.
pub async fn download_state<'e, E>(
    executor: E,
    share: &str,
) -> Result<(i64, Option<i64>), PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    Ok(sqlx::query_as(DOWNLOAD_STATE)
        .bind(share)
        .fetch_one(executor)
        .await?)
}

/// `false` when the download limit is already reached.
pub async fn count_download<'e, E>(
    executor: E,
    share: &str,
    now: Timestamp,
) -> Result<bool, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query(COUNT_DOWNLOAD)
        .bind(share)
        .bind(now.to_string())
        .execute(executor)
        .await?;
    Ok(result.rows_affected() == 1)
}

pub async fn file_source<'e, E>(
    executor: E,
    share: &ShareRow,
    file: &str,
) -> Result<Option<FileSource>, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query(FILE_SOURCE)
        .bind(share.owner.to_string())
        .bind(file)
        .fetch_optional(executor)
        .await?;
    row.as_ref().map(source_from).transpose()
}

pub async fn subtree_folders<'e, E>(
    executor: E,
    share: &ShareRow,
    folder: &str,
    max_depth: i64,
    limit: i64,
) -> Result<Vec<SubFolder>, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query(SUBTREE_FOLDERS)
        .bind(share.owner.to_string())
        .bind(folder)
        .bind(max_depth)
        .bind(limit)
        .fetch_all(executor)
        .await?;
    rows.iter()
        .map(|row| {
            Ok(SubFolder {
                id: column(row, "id")?,
                parent: column(row, "parent_id")?,
                name: column(row, "name")?,
            })
        })
        .collect()
}

pub async fn subtree_files<'e, E>(
    executor: E,
    share: &ShareRow,
    folder: &str,
    max_depth: i64,
    limit: i64,
) -> Result<Vec<FileSource>, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query(SUBTREE_FILES)
        .bind(share.owner.to_string())
        .bind(folder)
        .bind(max_depth)
        .bind(limit)
        .fetch_all(executor)
        .await?;
    rows.iter().map(source_from).collect()
}

/// Files this grant has already been counted for.
pub async fn counted_files<'e, E>(
    executor: E,
    share: &str,
    grant: &str,
) -> Result<std::collections::HashSet<String>, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    Ok(sqlx::query_scalar(COUNTED_FILES)
        .bind(share)
        .bind(grant)
        .fetch_all(executor)
        .await?
        .into_iter()
        .collect())
}

/// `false` when `downloads` more would pass the download limit.
pub async fn count_downloads<'e, E>(
    executor: E,
    share: &str,
    downloads: i64,
    now: Timestamp,
) -> Result<bool, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query(COUNT_DOWNLOADS)
        .bind(share)
        .bind(downloads)
        .bind(now.to_string())
        .execute(executor)
        .await?;
    Ok(result.rows_affected() == 1)
}

pub async fn root_items<'e, E>(
    executor: E,
    share: &ShareRow,
) -> Result<Vec<PublicShareEntry>, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query(ROOT_ITEMS)
        .bind(&share.id)
        .bind(share.owner.to_string())
        .fetch_all(executor)
        .await?;
    rows.iter().map(entry_from).collect()
}

pub async fn chain<'e, E>(
    executor: E,
    share: &ShareRow,
    folder: &str,
) -> Result<Vec<ChainLink>, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query(CHAIN)
        .bind(share.owner.to_string())
        .bind(folder)
        .bind(&share.id)
        .fetch_all(executor)
        .await?;
    rows.iter()
        .map(|row| {
            Ok(ChainLink {
                id: column(row, "id")?,
                name: column(row, "name")?,
                deleting: flag(row, "deleting")?,
                shared: flag(row, "shared")?,
            })
        })
        .collect()
}

pub async fn file_placement<'e, E>(
    executor: E,
    share: &ShareRow,
    file: &str,
) -> Result<Option<FilePlacement>, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query(FILE_PLACEMENT)
        .bind(share.owner.to_string())
        .bind(file)
        .bind(&share.id)
        .fetch_optional(executor)
        .await?;
    row.map(|row| {
        Ok(FilePlacement {
            folder: column(&row, "folder_id")?,
            direct: flag(&row, "direct")?,
        })
    })
    .transpose()
}

pub async fn child_folders<'e, E>(
    executor: E,
    share: &ShareRow,
    folder: &str,
    limit: i64,
) -> Result<Vec<PublicShareEntry>, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    children(executor, CHILD_FOLDERS, share, folder, limit).await
}

pub async fn child_files<'e, E>(
    executor: E,
    share: &ShareRow,
    folder: &str,
    limit: i64,
) -> Result<Vec<PublicShareEntry>, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    children(executor, CHILD_FILES, share, folder, limit).await
}

async fn children<'e, E>(
    executor: E,
    sql: &'static str,
    share: &ShareRow,
    folder: &str,
    limit: i64,
) -> Result<Vec<PublicShareEntry>, PublicShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query(sql)
        .bind(share.owner.to_string())
        .bind(folder)
        .bind(limit)
        .fetch_all(executor)
        .await?;
    rows.iter().map(entry_from).collect()
}

fn share_from(row: &SqliteRow) -> Result<ShareRow, PublicShareError> {
    Ok(ShareRow {
        id: column(row, "id")?,
        owner: parsed(row, "owner_id")?,
        public_id: column(row, "public_id")?,
        alias: column(row, "alias")?,
        name: column(row, "name")?,
        description: column(row, "description")?,
        password_hash: column(row, "password_hash")?,
        expires_at: optional_parsed(row, "expires_at")?,
        max_views: column(row, "max_views")?,
        max_downloads: column(row, "max_downloads")?,
        view_count: column(row, "view_count")?,
        download_count: column(row, "download_count")?,
        is_active: flag(row, "is_active")?,
        suspended: flag(row, "suspended")?,
        show_owner: flag(row, "show_owner")?,
        notify_downloads: flag(row, "notify_downloads")?,
        owner_active: flag(row, "owner_active")?,
        owner_name: column(row, "owner_name")?,
        item_count: column(row, "item_count")?,
        created_at: parsed(row, "created_at")?,
    })
}

fn source_from(row: &SqliteRow) -> Result<FileSource, PublicShareError> {
    let size: i64 = column(row, "size_bytes")?;
    Ok(FileSource {
        id: column(row, "id")?,
        folder: column(row, "folder_id")?,
        name: column(row, "name")?,
        size: u64::try_from(size).map_err(|_| invariant("size_bytes"))?,
        object_key: column(row, "object_key")?,
        provider: column(row, "provider")?,
    })
}

fn entry_from(row: &SqliteRow) -> Result<PublicShareEntry, PublicShareError> {
    let kind: String = column(row, "kind")?;
    let kind = match kind.as_str() {
        "file" => PublicShareEntryKind::File,
        "folder" => PublicShareEntryKind::Folder,
        _ => return Err(invariant("kind")),
    };
    let updated_at: Timestamp = parsed(row, "updated_at")?;
    let created_at: Timestamp = parsed(row, "created_at")?;
    Ok(PublicShareEntry {
        kind,
        id: column(row, "id")?,
        name: column(row, "name")?,
        size_bytes: column(row, "size_bytes")?,
        mime_type: column(row, "mime_type")?,
        description: column(row, "description")?,
        created_at: created_at.to_string(),
        updated_at: updated_at.to_string(),
    })
}

fn column<'r, T>(row: &'r SqliteRow, name: &'static str) -> Result<T, PublicShareError>
where
    T: sqlx::Decode<'r, Sqlite> + sqlx::Type<Sqlite>,
{
    row.try_get(name).map_err(|_| invariant(name))
}

fn parsed<T: FromStr>(row: &SqliteRow, name: &'static str) -> Result<T, PublicShareError> {
    let text: String = column(row, name)?;
    text.parse().map_err(|_| invariant(name))
}

fn optional_parsed<T: FromStr>(
    row: &SqliteRow,
    name: &'static str,
) -> Result<Option<T>, PublicShareError> {
    let text: Option<String> = column(row, name)?;
    text.map(|text| text.parse().map_err(|_| invariant(name)))
        .transpose()
}

fn flag(row: &SqliteRow, name: &'static str) -> Result<bool, PublicShareError> {
    let value: i64 = column(row, name)?;
    Ok(value != 0)
}

const fn invariant(column: &'static str) -> PublicShareError {
    PublicShareError::RepositoryInvariant { column }
}
