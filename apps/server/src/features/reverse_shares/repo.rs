use std::str::FromStr;

use sqlx::sqlite::SqliteRow;
use sqlx::{QueryBuilder, Row, Sqlite, SqliteConnection};

use crate::domain::time::Timestamp;
use crate::features::users::model::UserId;
use crate::infra::http::pagination::{Conjunction, PageRequest};
use crate::storage::lifecycle::StorageObjectId;

use super::error::ReverseShareError;
use super::model::{
    FieldPolicy, PasswordFailureId, ReceivedFileId, ReceivedFileRecord, ReverseShareId,
    ReverseShareLayout, ReverseShareRecord, UploadSessionId,
};

macro_rules! rs_columns {
    () => {
        "rs.id, rs.owner_id, rs.public_id, rs.alias, rs.name, rs.description, rs.password_hash, \
         rs.is_active, rs.suspended_reason, rs.expires_at, rs.max_files, rs.max_file_size_bytes, \
         rs.max_total_bytes, rs.allowed_extensions, rs.name_field, rs.email_field, rs.description_field, rs.layout, \
         rs.notify_owner, rs.file_count, rs.total_bytes, rs.created_at, rs.updated_at"
    };
}

/// Links being deleted are invisible to their owner and to the public.
const FIND_OWNED: &str = concat!(
    "SELECT ",
    rs_columns!(),
    " FROM reverse_shares rs WHERE rs.id = ?1 AND rs.owner_id = ?2 \
      AND (rs.suspended_reason IS NULL OR rs.suspended_reason <> 'deleting')"
);

const LIST_PREFIX: &str = concat!(
    "SELECT ",
    rs_columns!(),
    " FROM reverse_shares rs WHERE (rs.suspended_reason IS NULL OR rs.suspended_reason <> 'deleting') \
      AND rs.owner_id = "
);

const COUNT_OWNED: &str = "SELECT COUNT(*) FROM reverse_shares \
    WHERE owner_id = ?1 AND (suspended_reason IS NULL OR suspended_reason <> 'deleting')";

const FIND_BY_ALIAS: &str = concat!(
    "SELECT ",
    rs_columns!(),
    ", u.is_active AS owner_active FROM reverse_shares rs JOIN users u ON u.id = rs.owner_id \
      WHERE rs.alias = ?1"
);

const FIND_BY_ID: &str = concat!(
    "SELECT ",
    rs_columns!(),
    ", u.is_active AS owner_active FROM reverse_shares rs JOIN users u ON u.id = rs.owner_id \
      WHERE rs.id = ?1"
);

const ALIAS_TAKEN: &str = "SELECT EXISTS (SELECT 1 FROM reverse_shares WHERE alias = ?1)";

const INSERT: &str = "INSERT INTO reverse_shares \
    (id, owner_id, public_id, alias, name, description, password_hash, is_active, expires_at, \
     max_files, max_file_size_bytes, allowed_extensions, name_field, email_field, \
     description_field, layout, notify_owner, created_at, updated_at, max_total_bytes) \
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?18, ?19)";

const UPDATE: &str = "UPDATE reverse_shares SET name = ?1, description = ?2, expires_at = ?3, \
    max_files = ?4, max_file_size_bytes = ?5, allowed_extensions = ?6, name_field = ?7, \
    email_field = ?8, description_field = ?9, layout = ?10, notify_owner = ?11, \
    is_active = ?12, alias = ?13, updated_at = ?14, max_total_bytes = ?17 \
    WHERE id = ?15 AND owner_id = ?16";

const SET_PASSWORD: &str = "UPDATE reverse_shares SET password_hash = ?1, updated_at = ?2 \
    WHERE id = ?3 AND owner_id = ?4";

const INVALIDATE_SESSIONS: &str = "UPDATE reverse_share_upload_sessions \
    SET state = 'invalidated', completed_at = COALESCE(completed_at, ?2) \
    WHERE reverse_share_id = ?1 AND state = 'active'";

/// Hides the link and gives its alias back at once. A link already being
/// deleted matches again, so that an interrupted delete can be resumed.
const MARK_DELETING: &str = "UPDATE reverse_shares SET is_active = 0, \
    suspended_at = COALESCE(suspended_at, ?3), suspended_reason = 'deleting', updated_at = ?3, \
    alias = ?4 WHERE id = ?1 AND owner_id = ?2";

/// Files and bytes the link holds or has promised: its received counters
/// plus every upload still on its way (counted at its declared size). Only
/// transfers that are still open are visited. Counted inside the admitting
/// transaction so that parallel sessions cannot overshoot.
const COMMITTED_AND_IN_FLIGHT: &str = "SELECT \
    rs.file_count + (SELECT COUNT(*) FROM reverse_share_upload_sessions s \
       JOIN transfer_sessions ts ON ts.reverse_share_upload_session_id = s.id \
        AND ts.state IN ('created','uploading','finalizing','failed') \
       JOIN transfer_session_files f ON f.transfer_session_id = ts.id \
        AND f.state IN ('pending','uploading','finalizing') \
      WHERE s.reverse_share_id = rs.id), \
    rs.total_bytes + (SELECT COALESCE(SUM(f.declared_size_bytes), 0) \
       FROM reverse_share_upload_sessions s \
       JOIN transfer_sessions ts ON ts.reverse_share_upload_session_id = s.id \
        AND ts.state IN ('created','uploading','finalizing','failed') \
       JOIN transfer_session_files f ON f.transfer_session_id = ts.id \
        AND f.state IN ('pending','uploading','finalizing') \
      WHERE s.reverse_share_id = rs.id) \
    FROM reverse_shares rs WHERE rs.id = ?1";

/// What the link has taken in: its counters, which a move to My Files leaves
/// as they are (the link's limit is what its uploaders were promised), while a
/// delete or the retention gives the room back.
const RECEIVED_TOTALS: &str = "SELECT file_count, total_bytes FROM reverse_shares WHERE id = ?1";

const INSERT_SESSION: &str = "INSERT INTO reverse_share_upload_sessions \
    (id, reverse_share_id, token_hash, uploader_name, uploader_email, uploader_email_normalized, \
     submission_description, locale, password_verified_at, created_at, expires_at, \
     last_activity_at, ip, user_agent) \
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?10, ?12, ?13)";

const FIND_SESSION: &str = "SELECT id, state, uploader_name, uploader_email, \
    submission_description, locale, ip, files_uploaded, bytes_uploaded, expires_at, \
    last_activity_at FROM reverse_share_upload_sessions \
    WHERE token_hash = ?1 AND reverse_share_id = ?2";

const FIND_SESSION_BY_ID: &str = "SELECT id, state, uploader_name, uploader_email, \
    submission_description, locale, ip, files_uploaded, bytes_uploaded, expires_at, \
    last_activity_at FROM reverse_share_upload_sessions WHERE id = ?1";

const TOUCH_SESSION: &str = "UPDATE reverse_share_upload_sessions \
    SET expires_at = ?2, last_activity_at = ?3 WHERE id = ?1 AND state = 'active'";

/// Open transfers of an upload session follow its expiry, and so do the
/// quota holds they took: an anonymous transfer never outlives its session.
const EXTEND_TRANSFERS: &str = "UPDATE transfer_sessions SET expires_at = ?2 \
    WHERE reverse_share_upload_session_id = ?1 \
      AND state IN ('created','uploading','finalizing','failed') AND expires_at < ?2";

const EXTEND_HOLDS: &str = "UPDATE quota_reservations SET expires_at = ?2 \
    WHERE state = 'held' AND expires_at < ?2 AND transfer_session_id IN \
      (SELECT id FROM transfer_sessions WHERE reverse_share_upload_session_id = ?1 \
          AND state IN ('created','uploading','finalizing','failed'))";

const SESSION_LIVE_TRANSFERS: &str = "SELECT id FROM transfer_sessions \
    WHERE reverse_share_upload_session_id = ?1 \
      AND state IN ('created','uploading','finalizing','failed') ORDER BY id LIMIT 1000";

const COMPLETE_SESSION: &str = "UPDATE reverse_share_upload_sessions \
    SET state = 'completed', completed_at = ?2, last_activity_at = ?2 \
    WHERE id = ?1 AND state = 'active'";

const SESSION_UPLOADED: &str = "UPDATE reverse_share_upload_sessions \
    SET files_uploaded = files_uploaded + 1, bytes_uploaded = bytes_uploaded + ?2, \
        last_activity_at = ?3 WHERE id = ?1";

const SESSION_FILE_NAMES: &str = "SELECT name FROM received_files \
    WHERE upload_session_id = ?1 ORDER BY received_at, id LIMIT ?2";

/// Files of a link received after its last owner notification.
const LINK_FILE_NAMES_SINCE: &str = "SELECT name FROM received_files \
    WHERE reverse_share_id = ?1 AND received_at > ?2 ORDER BY received_at, id LIMIT ?3";

const OWNER_NOTIFIED_AT: &str = "SELECT owner_notified_at FROM reverse_shares WHERE id = ?1";

const SET_OWNER_NOTIFIED: &str = "UPDATE reverse_shares SET owner_notified_at = ?2 WHERE id = ?1";

const COUNT_FAILURES: &str =
    "SELECT COUNT(*), MIN(occurred_at) FROM reverse_share_password_failures \
    WHERE reverse_share_id = ?1 AND occurred_at > ?2";

const COUNT_FAILURES_FROM: &str =
    "SELECT COUNT(*), MIN(occurred_at) FROM reverse_share_password_failures \
    WHERE reverse_share_id = ?1 AND ip = ?2 AND occurred_at > ?3";

const NEWEST_FAILURE: &str = "SELECT MAX(occurred_at) FROM reverse_share_password_failures \
    WHERE reverse_share_id = ?1";

const DELETE_FAILURE: &str = "DELETE FROM reverse_share_password_failures WHERE id = ?1";

const INSERT_FAILURE: &str = "INSERT INTO reverse_share_password_failures \
    (id, reverse_share_id, occurred_at, ip) VALUES (?1, ?2, ?3, ?4)";

const PRUNE_FAILURES: &str =
    "DELETE FROM reverse_share_password_failures WHERE reverse_share_id = ?1 AND occurred_at <= ?2";

const ADD_RECEIVED: &str = "UPDATE reverse_shares SET file_count = file_count + 1, \
    total_bytes = total_bytes + ?2 WHERE id = ?1";

const REMOVE_RECEIVED_COUNTERS: &str = "UPDATE reverse_shares \
    SET file_count = MAX(file_count - ?2, 0), total_bytes = MAX(total_bytes - ?3, 0) WHERE id = ?1";

macro_rules! received_columns {
    () => {
        "r.id, r.name, r.directory, r.description, r.size_bytes, r.mime_type, r.uploader_name, \
         r.uploader_email, r.received_at"
    };
}

const LIST_RECEIVED: &str = concat!(
    "SELECT ",
    received_columns!(),
    " FROM received_files r JOIN storage_objects o ON o.id = r.storage_object_id \
      WHERE r.reverse_share_id = ?1 AND r.owner_id = ?2 AND o.state = 'active' \
        AND (r.expires_at IS NULL OR r.expires_at > ?3) \
      ORDER BY r.received_at DESC, r.id DESC"
);

const FIND_RECEIVED: &str = concat!(
    "SELECT ",
    received_columns!(),
    ", r.reverse_share_id, r.storage_object_id \
      FROM received_files r JOIN storage_objects o ON o.id = r.storage_object_id \
      JOIN reverse_shares rs ON rs.id = r.reverse_share_id \
      WHERE r.id = ?1 AND r.owner_id = ?2 AND o.state = 'active' \
        AND (r.expires_at IS NULL OR r.expires_at > ?3) \
        AND (rs.suspended_reason IS NULL OR rs.suspended_reason <> 'deleting')"
);

const ARCHIVE_ENTRIES: &str = "SELECT r.directory, r.name, r.size_bytes, o.object_key, o.provider \
    FROM received_files r JOIN storage_objects o ON o.id = r.storage_object_id \
    WHERE r.reverse_share_id = ?1 AND r.owner_id = ?2 AND o.state = 'active' \
      AND (r.expires_at IS NULL OR r.expires_at > ?4) \
    ORDER BY r.received_at, r.id LIMIT ?3";

const DOOMED_RECEIVED: &str = "SELECT id, storage_object_id, size_bytes FROM received_files \
    WHERE reverse_share_id = ?1 ORDER BY id LIMIT ?2";

const DELETE_RECEIVED: &str = "DELETE FROM received_files WHERE id = ?1 AND owner_id = ?2";

/// Every received file of a link that can move now, shallow folders first.
const LIST_MOVABLE: &str = concat!(
    "SELECT ",
    received_columns!(),
    ", r.reverse_share_id, r.storage_object_id \
      FROM received_files r JOIN storage_objects o ON o.id = r.storage_object_id \
      JOIN reverse_shares rs ON rs.id = r.reverse_share_id \
      WHERE r.reverse_share_id = ?1 AND r.owner_id = ?2 AND o.state = 'active' \
        AND (r.expires_at IS NULL OR r.expires_at > ?3) \
        AND (rs.suspended_reason IS NULL OR rs.suspended_reason <> 'deleting') \
      ORDER BY r.directory_normalized, r.name_normalized, r.id"
);

const TRANSFER_REFERENCES: &str = "SELECT \
    (SELECT COUNT(*) FROM transfer_sessions ts JOIN reverse_share_upload_sessions s \
        ON s.id = ts.reverse_share_upload_session_id WHERE s.reverse_share_id = ?1) + \
    (SELECT COUNT(*) FROM tus_uploads t JOIN reverse_share_upload_sessions s \
        ON s.id = t.reverse_share_upload_session_id WHERE s.reverse_share_id = ?1) + \
    (SELECT COUNT(*) FROM s3_multipart_uploads m JOIN reverse_share_upload_sessions s \
        ON s.id = m.reverse_share_upload_session_id WHERE s.reverse_share_id = ?1) + \
    (SELECT COUNT(*) FROM received_files r WHERE r.reverse_share_id = ?1) + \
    (SELECT COUNT(*) FROM reverse_share_assets a WHERE a.reverse_share_id = ?1)";

const LIVE_TRANSFER_SESSIONS: &str = "SELECT ts.id FROM transfer_sessions ts \
    JOIN reverse_share_upload_sessions s ON s.id = ts.reverse_share_upload_session_id \
    WHERE s.reverse_share_id = ?1 AND ts.state IN ('created','uploading','finalizing','failed')";

const PURGE_SESSIONS: &str =
    "DELETE FROM reverse_share_upload_sessions WHERE reverse_share_id = ?1";

const PURGE_SHARE: &str = "DELETE FROM reverse_shares WHERE id = ?1 AND owner_id = ?2";

pub struct InsertReverseShare<'a> {
    pub id: ReverseShareId,
    pub owner: UserId,
    pub public_id: &'a str,
    pub alias: &'a str,
    pub stored: StoredReverseShare<'a>,
    pub password_hash: Option<&'a str>,
    pub at: Timestamp,
}

pub struct StoredReverseShare<'a> {
    pub name: Option<&'a str>,
    pub description: Option<&'a str>,
    pub expires_at: Option<Timestamp>,
    pub max_files: Option<i64>,
    pub max_file_size_bytes: Option<i64>,
    pub max_total_bytes: Option<i64>,
    pub allowed_extensions: Option<&'a [String]>,
    pub name_field: FieldPolicy,
    pub email_field: FieldPolicy,
    pub description_field: FieldPolicy,
    pub layout: ReverseShareLayout,
    pub notify_owner: bool,
    pub is_active: bool,
}

fn extensions_json(extensions: Option<&[String]>) -> Result<Option<String>, ReverseShareError> {
    extensions
        .map(|list| serde_json::to_string(list).map_err(|_| invariant("allowed_extensions")))
        .transpose()
}

pub async fn insert(
    connection: &mut SqliteConnection,
    row: &InsertReverseShare<'_>,
) -> Result<(), ReverseShareError> {
    let stored = &row.stored;
    sqlx::query(INSERT)
        .bind(row.id.to_string())
        .bind(row.owner.to_string())
        .bind(row.public_id)
        .bind(row.alias)
        .bind(stored.name)
        .bind(stored.description)
        .bind(row.password_hash)
        .bind(i64::from(stored.is_active))
        .bind(stored.expires_at.map(|at| at.to_string()))
        .bind(stored.max_files)
        .bind(stored.max_file_size_bytes)
        .bind(extensions_json(stored.allowed_extensions)?)
        .bind(stored.name_field.as_str())
        .bind(stored.email_field.as_str())
        .bind(stored.description_field.as_str())
        .bind(stored.layout.as_str())
        .bind(i64::from(stored.notify_owner))
        .bind(row.at.to_string())
        .bind(stored.max_total_bytes)
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn update(
    connection: &mut SqliteConnection,
    owner: UserId,
    id: ReverseShareId,
    stored: &StoredReverseShare<'_>,
    alias: &str,
    at: Timestamp,
) -> Result<(), ReverseShareError> {
    sqlx::query(UPDATE)
        .bind(stored.name)
        .bind(stored.description)
        .bind(stored.expires_at.map(|at| at.to_string()))
        .bind(stored.max_files)
        .bind(stored.max_file_size_bytes)
        .bind(extensions_json(stored.allowed_extensions)?)
        .bind(stored.name_field.as_str())
        .bind(stored.email_field.as_str())
        .bind(stored.description_field.as_str())
        .bind(stored.layout.as_str())
        .bind(i64::from(stored.notify_owner))
        .bind(i64::from(stored.is_active))
        .bind(alias)
        .bind(at.to_string())
        .bind(id.to_string())
        .bind(owner.to_string())
        .bind(stored.max_total_bytes)
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn set_password(
    connection: &mut SqliteConnection,
    owner: UserId,
    id: ReverseShareId,
    hash: Option<&str>,
    at: Timestamp,
) -> Result<bool, ReverseShareError> {
    let changed = sqlx::query(SET_PASSWORD)
        .bind(hash)
        .bind(at.to_string())
        .bind(id.to_string())
        .bind(owner.to_string())
        .execute(connection)
        .await?
        .rows_affected();
    Ok(changed == 1)
}

pub async fn invalidate_sessions(
    connection: &mut SqliteConnection,
    id: ReverseShareId,
    at: Timestamp,
) -> Result<u64, ReverseShareError> {
    Ok(sqlx::query(INVALIDATE_SESSIONS)
        .bind(id.to_string())
        .bind(at.to_string())
        .execute(connection)
        .await?
        .rows_affected())
}

/// The alias a link being deleted moves to, so that its own alias can be
/// taken again at once. Owner-chosen aliases never start with two hyphens.
pub fn tombstone_alias(id: ReverseShareId) -> String {
    format!("--{id}")
}

pub async fn mark_deleting(
    connection: &mut SqliteConnection,
    owner: UserId,
    id: ReverseShareId,
    at: Timestamp,
) -> Result<bool, ReverseShareError> {
    let changed = sqlx::query(MARK_DELETING)
        .bind(id.to_string())
        .bind(owner.to_string())
        .bind(at.to_string())
        .bind(tombstone_alias(id))
        .execute(connection)
        .await?
        .rows_affected();
    Ok(changed == 1)
}

pub async fn find_owned<'e, E>(
    executor: E,
    owner: UserId,
    id: ReverseShareId,
) -> Result<Option<ReverseShareRecord>, ReverseShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query(FIND_OWNED)
        .bind(id.to_string())
        .bind(owner.to_string())
        .fetch_optional(executor)
        .await?;
    row.as_ref().map(record_from).transpose()
}

/// The link and whether its owner's account is active.
pub async fn find_by_alias<'e, E>(
    executor: E,
    alias: &str,
) -> Result<Option<(ReverseShareRecord, bool)>, ReverseShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query(FIND_BY_ALIAS)
        .bind(alias)
        .fetch_optional(executor)
        .await?;
    row.as_ref()
        .map(|row| Ok((record_from(row)?, flag(row, "owner_active")?)))
        .transpose()
}

pub async fn find_by_id<'e, E>(
    executor: E,
    id: &str,
) -> Result<Option<(ReverseShareRecord, bool)>, ReverseShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query(FIND_BY_ID)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    row.as_ref()
        .map(|row| Ok((record_from(row)?, flag(row, "owner_active")?)))
        .transpose()
}

pub async fn list<'e, E>(
    executor: E,
    owner: UserId,
    page: &PageRequest,
) -> Result<Vec<ReverseShareRecord>, ReverseShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let mut query = QueryBuilder::<Sqlite>::new(LIST_PREFIX);
    query.push_bind(owner.to_string());
    page.push_keyset(&mut query, Conjunction::And);
    page.push_order_and_limit(&mut query);
    let rows = query.build().fetch_all(executor).await?;
    rows.iter().map(record_from).collect()
}

pub async fn count<'e, E>(executor: E, owner: UserId) -> Result<u64, ReverseShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let total: i64 = sqlx::query_scalar(COUNT_OWNED)
        .bind(owner.to_string())
        .fetch_one(executor)
        .await?;
    u64::try_from(total).map_err(|_| invariant("count"))
}

pub async fn alias_taken(
    connection: &mut SqliteConnection,
    alias: &str,
) -> Result<bool, ReverseShareError> {
    let taken: i64 = sqlx::query_scalar(ALIAS_TAKEN)
        .bind(alias)
        .fetch_one(connection)
        .await?;
    Ok(taken != 0)
}

/// What a link holds: a file count and a byte total.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkUsage {
    pub files: i64,
    pub bytes: i64,
}

pub async fn committed_and_in_flight<'e, E>(
    executor: E,
    id: ReverseShareId,
) -> Result<LinkUsage, ReverseShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let row: Option<(i64, i64)> = sqlx::query_as(COMMITTED_AND_IN_FLIGHT)
        .bind(id.to_string())
        .fetch_optional(executor)
        .await?;
    let (files, bytes) = row.unwrap_or((0, 0));
    Ok(LinkUsage { files, bytes })
}

pub async fn received_totals<'e, E>(
    executor: E,
    id: ReverseShareId,
) -> Result<LinkUsage, ReverseShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let (files, bytes): (i64, i64) = sqlx::query_as(RECEIVED_TOTALS)
        .bind(id.to_string())
        .fetch_one(executor)
        .await?;
    Ok(LinkUsage { files, bytes })
}

// ---- upload sessions ----

pub struct NewUploadSession<'a> {
    pub id: UploadSessionId,
    pub reverse_share: ReverseShareId,
    pub token_hash: &'a str,
    pub uploader_name: Option<&'a str>,
    pub uploader_email: Option<&'a str>,
    pub uploader_email_normalized: Option<&'a str>,
    pub description: Option<&'a str>,
    pub locale: &'a str,
    pub password_verified_at: Option<Timestamp>,
    pub at: Timestamp,
    pub expires_at: Timestamp,
    pub ip: Option<&'a str>,
    pub user_agent: Option<&'a str>,
}

#[derive(Debug, Clone)]
pub struct UploadSessionRecord {
    pub id: UploadSessionId,
    pub state: String,
    pub uploader_name: Option<String>,
    pub uploader_email: Option<String>,
    pub description: Option<String>,
    pub ip: Option<String>,
    pub files_uploaded: i64,
    pub bytes_uploaded: i64,
    pub expires_at: Timestamp,
    pub last_activity_at: Timestamp,
}

pub async fn insert_session(
    connection: &mut SqliteConnection,
    session: &NewUploadSession<'_>,
) -> Result<(), ReverseShareError> {
    sqlx::query(INSERT_SESSION)
        .bind(session.id.to_string())
        .bind(session.reverse_share.to_string())
        .bind(session.token_hash)
        .bind(session.uploader_name)
        .bind(session.uploader_email)
        .bind(session.uploader_email_normalized)
        .bind(session.description)
        .bind(session.locale)
        .bind(session.password_verified_at.map(|at| at.to_string()))
        .bind(session.at.to_string())
        .bind(session.expires_at.to_string())
        .bind(session.ip)
        .bind(session.user_agent)
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn find_session<'e, E>(
    executor: E,
    token_hash: &str,
    reverse_share: ReverseShareId,
) -> Result<Option<UploadSessionRecord>, ReverseShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query(FIND_SESSION)
        .bind(token_hash)
        .bind(reverse_share.to_string())
        .fetch_optional(executor)
        .await?;
    row.as_ref().map(session_from).transpose()
}

pub async fn find_session_by_id<'e, E>(
    executor: E,
    id: UploadSessionId,
) -> Result<Option<UploadSessionRecord>, ReverseShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query(FIND_SESSION_BY_ID)
        .bind(id.to_string())
        .fetch_optional(executor)
        .await?;
    row.as_ref().map(session_from).transpose()
}

pub async fn touch_session(
    connection: &mut SqliteConnection,
    id: UploadSessionId,
    expires_at: Timestamp,
    at: Timestamp,
) -> Result<(), ReverseShareError> {
    sqlx::query(TOUCH_SESSION)
        .bind(id.to_string())
        .bind(expires_at.to_string())
        .bind(at.to_string())
        .execute(connection)
        .await?;
    Ok(())
}

/// Moves the open transfers of an upload session, and their quota holds,
/// to the session's new expiry.
pub async fn extend_transfers(
    connection: &mut SqliteConnection,
    id: UploadSessionId,
    expires_at: Timestamp,
) -> Result<(), ReverseShareError> {
    sqlx::query(EXTEND_TRANSFERS)
        .bind(id.to_string())
        .bind(expires_at.to_string())
        .execute(&mut *connection)
        .await?;
    sqlx::query(EXTEND_HOLDS)
        .bind(id.to_string())
        .bind(expires_at.to_string())
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn session_live_transfers(
    connection: &mut SqliteConnection,
    id: UploadSessionId,
) -> Result<Vec<String>, ReverseShareError> {
    Ok(sqlx::query_scalar(SESSION_LIVE_TRANSFERS)
        .bind(id.to_string())
        .fetch_all(connection)
        .await?)
}

pub async fn complete_session(
    connection: &mut SqliteConnection,
    id: UploadSessionId,
    at: Timestamp,
) -> Result<bool, ReverseShareError> {
    let changed = sqlx::query(COMPLETE_SESSION)
        .bind(id.to_string())
        .bind(at.to_string())
        .execute(connection)
        .await?
        .rows_affected();
    Ok(changed == 1)
}

pub async fn session_uploaded(
    connection: &mut SqliteConnection,
    id: UploadSessionId,
    bytes: i64,
    at: Timestamp,
) -> Result<(), ReverseShareError> {
    sqlx::query(SESSION_UPLOADED)
        .bind(id.to_string())
        .bind(bytes)
        .bind(at.to_string())
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn session_file_names(
    connection: &mut SqliteConnection,
    id: UploadSessionId,
    limit: i64,
) -> Result<Vec<String>, ReverseShareError> {
    Ok(sqlx::query_scalar(SESSION_FILE_NAMES)
        .bind(id.to_string())
        .bind(limit)
        .fetch_all(connection)
        .await?)
}

pub async fn link_file_names_since(
    connection: &mut SqliteConnection,
    id: ReverseShareId,
    since: Timestamp,
    limit: i64,
) -> Result<Vec<String>, ReverseShareError> {
    Ok(sqlx::query_scalar(LINK_FILE_NAMES_SINCE)
        .bind(id.to_string())
        .bind(since.to_string())
        .bind(limit)
        .fetch_all(connection)
        .await?)
}

pub async fn owner_notified_at(
    connection: &mut SqliteConnection,
    id: ReverseShareId,
) -> Result<Option<Timestamp>, ReverseShareError> {
    let at: Option<Option<String>> = sqlx::query_scalar(OWNER_NOTIFIED_AT)
        .bind(id.to_string())
        .fetch_optional(connection)
        .await?;
    at.flatten()
        .map(|text| text.parse().map_err(|_| invariant("owner_notified_at")))
        .transpose()
}

pub async fn set_owner_notified(
    connection: &mut SqliteConnection,
    id: ReverseShareId,
    at: Timestamp,
) -> Result<(), ReverseShareError> {
    sqlx::query(SET_OWNER_NOTIFIED)
        .bind(id.to_string())
        .bind(at.to_string())
        .execute(connection)
        .await?;
    Ok(())
}

// ---- password failure budget ----

/// Failures since `since` and the oldest of them.
pub async fn failures_since<'e, E>(
    executor: E,
    id: ReverseShareId,
    since: Timestamp,
) -> Result<(i64, Option<Timestamp>), ReverseShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let (count, oldest): (i64, Option<String>) = sqlx::query_as(COUNT_FAILURES)
        .bind(id.to_string())
        .bind(since.to_string())
        .fetch_one(executor)
        .await?;
    let oldest = oldest
        .map(|text| text.parse().map_err(|_| invariant("occurred_at")))
        .transpose()?;
    Ok((count, oldest))
}

/// Failed password attempts on one link from one client address.
pub async fn failures_from<'e, E>(
    executor: E,
    id: ReverseShareId,
    ip: &str,
    since: Timestamp,
) -> Result<(i64, Option<Timestamp>), ReverseShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let (count, oldest): (i64, Option<String>) = sqlx::query_as(COUNT_FAILURES_FROM)
        .bind(id.to_string())
        .bind(ip)
        .bind(since.to_string())
        .fetch_one(executor)
        .await?;
    let oldest = oldest
        .map(|text| text.parse().map_err(|_| invariant("occurred_at")))
        .transpose()?;
    Ok((count, oldest))
}

/// The most recent failed (or still pending) attempt on a link.
pub async fn newest_failure(
    connection: &mut SqliteConnection,
    id: ReverseShareId,
) -> Result<Option<Timestamp>, ReverseShareError> {
    let newest: Option<String> = sqlx::query_scalar(NEWEST_FAILURE)
        .bind(id.to_string())
        .fetch_one(connection)
        .await?;
    newest
        .map(|text| text.parse().map_err(|_| invariant("occurred_at")))
        .transpose()
}

/// Withdraws an attempt that was reserved before the password was checked
/// and turned out right.
pub async fn delete_failure(
    connection: &mut SqliteConnection,
    failure: PasswordFailureId,
) -> Result<(), ReverseShareError> {
    sqlx::query(DELETE_FAILURE)
        .bind(failure.to_string())
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn record_failure(
    connection: &mut SqliteConnection,
    failure: PasswordFailureId,
    id: ReverseShareId,
    at: Timestamp,
    ip: Option<&str>,
    prune_before: Timestamp,
) -> Result<(), ReverseShareError> {
    sqlx::query(PRUNE_FAILURES)
        .bind(id.to_string())
        .bind(prune_before.to_string())
        .execute(&mut *connection)
        .await?;
    sqlx::query(INSERT_FAILURE)
        .bind(failure.to_string())
        .bind(id.to_string())
        .bind(at.to_string())
        .bind(ip)
        .execute(connection)
        .await?;
    Ok(())
}

// ---- received files ----

pub async fn add_received(
    connection: &mut SqliteConnection,
    id: &str,
    bytes: i64,
) -> Result<(), ReverseShareError> {
    sqlx::query(ADD_RECEIVED)
        .bind(id)
        .bind(bytes)
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn remove_received_counters(
    connection: &mut SqliteConnection,
    id: &str,
    files: i64,
    bytes: i64,
) -> Result<(), ReverseShareError> {
    sqlx::query(REMOVE_RECEIVED_COUNTERS)
        .bind(id)
        .bind(files)
        .bind(bytes)
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn list_received<'e, E>(
    executor: E,
    owner: UserId,
    id: ReverseShareId,
    now: Timestamp,
) -> Result<Vec<ReceivedFileRecord>, ReverseShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query(LIST_RECEIVED)
        .bind(id.to_string())
        .bind(owner.to_string())
        .bind(now.to_string())
        .fetch_all(executor)
        .await?;
    rows.iter().map(received_from).collect()
}

#[derive(Debug, Clone)]
pub struct ReceivedObject {
    pub record: ReceivedFileRecord,
    pub reverse_share_id: String,
    pub storage_object_id: StorageObjectId,
}

pub async fn list_movable(
    connection: &mut SqliteConnection,
    owner: UserId,
    id: ReverseShareId,
    now: Timestamp,
) -> Result<Vec<ReceivedObject>, ReverseShareError> {
    let rows = sqlx::query(LIST_MOVABLE)
        .bind(id.to_string())
        .bind(owner.to_string())
        .bind(now.to_string())
        .fetch_all(connection)
        .await?;
    rows.iter()
        .map(|row| {
            Ok(ReceivedObject {
                record: received_from(row)?,
                reverse_share_id: column(row, "reverse_share_id")?,
                storage_object_id: parsed(row, "storage_object_id")?,
            })
        })
        .collect()
}

pub async fn find_received<'e, E>(
    executor: E,
    owner: UserId,
    id: ReceivedFileId,
    now: Timestamp,
) -> Result<Option<ReceivedObject>, ReverseShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query(FIND_RECEIVED)
        .bind(id.to_string())
        .bind(owner.to_string())
        .bind(now.to_string())
        .fetch_optional(executor)
        .await?;
    row.as_ref()
        .map(|row| {
            Ok(ReceivedObject {
                record: received_from(row)?,
                reverse_share_id: column(row, "reverse_share_id")?,
                storage_object_id: parsed(row, "storage_object_id")?,
            })
        })
        .transpose()
}

#[derive(Debug, Clone)]
pub struct ArchiveEntry {
    /// `/`-separated folder of the file; empty at the root.
    pub directory: String,
    pub name: String,
    pub size_bytes: i64,
    pub object_key: String,
    pub provider: String,
}

pub async fn archive_entries<'e, E>(
    executor: E,
    owner: UserId,
    id: ReverseShareId,
    limit: i64,
    now: Timestamp,
) -> Result<Vec<ArchiveEntry>, ReverseShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let rows: Vec<(String, String, i64, String, String)> = sqlx::query_as(ARCHIVE_ENTRIES)
        .bind(id.to_string())
        .bind(owner.to_string())
        .bind(limit)
        .bind(now.to_string())
        .fetch_all(executor)
        .await?;
    Ok(rows
        .into_iter()
        .map(
            |(directory, name, size_bytes, object_key, provider)| ArchiveEntry {
                directory,
                name,
                size_bytes,
                object_key,
                provider,
            },
        )
        .collect())
}

pub struct DoomedReceived {
    pub id: String,
    pub storage_object_id: StorageObjectId,
    pub size_bytes: i64,
}

pub async fn doomed_received(
    connection: &mut SqliteConnection,
    id: ReverseShareId,
    limit: i64,
) -> Result<Vec<DoomedReceived>, ReverseShareError> {
    let rows: Vec<(String, String, i64)> = sqlx::query_as(DOOMED_RECEIVED)
        .bind(id.to_string())
        .bind(limit)
        .fetch_all(connection)
        .await?;
    rows.into_iter()
        .map(|(id, object, size_bytes)| {
            Ok(DoomedReceived {
                id,
                storage_object_id: object.parse().map_err(|_| invariant("storage_object_id"))?,
                size_bytes,
            })
        })
        .collect()
}

pub async fn delete_received(
    connection: &mut SqliteConnection,
    owner: UserId,
    id: &str,
) -> Result<bool, ReverseShareError> {
    let removed = sqlx::query(DELETE_RECEIVED)
        .bind(id)
        .bind(owner.to_string())
        .execute(connection)
        .await?
        .rows_affected();
    Ok(removed == 1)
}

pub async fn live_transfer_sessions(
    connection: &mut SqliteConnection,
    id: ReverseShareId,
) -> Result<Vec<String>, ReverseShareError> {
    Ok(sqlx::query_scalar(LIVE_TRANSFER_SESSIONS)
        .bind(id.to_string())
        .fetch_all(connection)
        .await?)
}

/// Removes the link row and its sessions when nothing references them any
/// more. Returns `false` when transfer history still points at the link; the
/// link then stays as an invisible tombstone.
pub async fn purge_if_unreferenced(
    connection: &mut SqliteConnection,
    owner: UserId,
    id: ReverseShareId,
) -> Result<bool, ReverseShareError> {
    let references: i64 = sqlx::query_scalar(TRANSFER_REFERENCES)
        .bind(id.to_string())
        .fetch_one(&mut *connection)
        .await?;
    if references > 0 {
        return Ok(false);
    }
    sqlx::query("UPDATE received_files SET upload_session_id = NULL WHERE reverse_share_id = ?1")
        .bind(id.to_string())
        .execute(&mut *connection)
        .await?;
    sqlx::query(PURGE_SESSIONS)
        .bind(id.to_string())
        .execute(&mut *connection)
        .await?;
    let removed = sqlx::query(PURGE_SHARE)
        .bind(id.to_string())
        .bind(owner.to_string())
        .execute(connection)
        .await?
        .rows_affected();
    Ok(removed == 1)
}

fn record_from(row: &SqliteRow) -> Result<ReverseShareRecord, ReverseShareError> {
    let extensions: Option<String> = column(row, "allowed_extensions")?;
    let allowed_extensions = extensions
        .map(|text| serde_json::from_str::<Vec<String>>(&text))
        .transpose()
        .map_err(|_| invariant("allowed_extensions"))?;
    let field = |name: &'static str| -> Result<FieldPolicy, ReverseShareError> {
        let text: String = column(row, name)?;
        FieldPolicy::parse(&text).ok_or(invariant(name))
    };
    let layout: String = column(row, "layout")?;
    Ok(ReverseShareRecord {
        id: parsed(row, "id")?,
        owner: parsed(row, "owner_id")?,
        public_id: column(row, "public_id")?,
        alias: column(row, "alias")?,
        name: column(row, "name")?,
        description: column(row, "description")?,
        password_hash: column(row, "password_hash")?,
        is_active: flag(row, "is_active")?,
        suspended_reason: column(row, "suspended_reason")?,
        expires_at: optional_parsed(row, "expires_at")?,
        max_files: column(row, "max_files")?,
        max_file_size_bytes: column(row, "max_file_size_bytes")?,
        max_total_bytes: column(row, "max_total_bytes")?,
        allowed_extensions,
        name_field: field("name_field")?,
        email_field: field("email_field")?,
        description_field: field("description_field")?,
        layout: ReverseShareLayout::parse(&layout).ok_or(invariant("layout"))?,
        notify_owner: flag(row, "notify_owner")?,
        file_count: column(row, "file_count")?,
        total_bytes: column(row, "total_bytes")?,
        created_at: parsed(row, "created_at")?,
        updated_at: parsed(row, "updated_at")?,
    })
}

fn session_from(row: &SqliteRow) -> Result<UploadSessionRecord, ReverseShareError> {
    Ok(UploadSessionRecord {
        id: parsed(row, "id")?,
        state: column(row, "state")?,
        uploader_name: column(row, "uploader_name")?,
        uploader_email: column(row, "uploader_email")?,
        description: column(row, "submission_description")?,
        ip: column(row, "ip")?,
        files_uploaded: column(row, "files_uploaded")?,
        bytes_uploaded: column(row, "bytes_uploaded")?,
        expires_at: parsed(row, "expires_at")?,
        last_activity_at: parsed(row, "last_activity_at")?,
    })
}

fn received_from(row: &SqliteRow) -> Result<ReceivedFileRecord, ReverseShareError> {
    Ok(ReceivedFileRecord {
        id: parsed(row, "id")?,
        name: column(row, "name")?,
        directory: column(row, "directory")?,
        description: column(row, "description")?,
        size_bytes: column(row, "size_bytes")?,
        mime_type: column(row, "mime_type")?,
        uploader_name: column(row, "uploader_name")?,
        uploader_email: column(row, "uploader_email")?,
        received_at: parsed(row, "received_at")?,
    })
}

fn column<'r, T>(row: &'r SqliteRow, name: &'static str) -> Result<T, ReverseShareError>
where
    T: sqlx::Decode<'r, Sqlite> + sqlx::Type<Sqlite>,
{
    row.try_get(name).map_err(|_| invariant(name))
}

fn parsed<T: FromStr>(row: &SqliteRow, name: &'static str) -> Result<T, ReverseShareError> {
    let text: String = column(row, name)?;
    text.parse().map_err(|_| invariant(name))
}

fn optional_parsed<T: FromStr>(
    row: &SqliteRow,
    name: &'static str,
) -> Result<Option<T>, ReverseShareError> {
    let text: Option<String> = column(row, name)?;
    text.map(|text| text.parse().map_err(|_| invariant(name)))
        .transpose()
}

fn flag(row: &SqliteRow, name: &'static str) -> Result<bool, ReverseShareError> {
    let value: i64 = column(row, name)?;
    Ok(value != 0)
}

const fn invariant(column: &'static str) -> ReverseShareError {
    ReverseShareError::RepositoryInvariant { column }
}
