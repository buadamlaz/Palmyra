//! Deleting a user. The request closes the account at once: its sessions,
//! links and personal data go and its name and address are free again. What it
//! stored is removed in batches by the transfer reaper, which drops the user
//! row itself once nothing refers to it any more. Until then the row is an
//! invisible, anonymous tombstone.

use std::fmt;

use serde::Serialize;
use sqlx::sqlite::SqliteRow;
use sqlx::{Row, Sqlite, SqliteConnection};
use utoipa::ToSchema;

use crate::domain::bytes::ByteSize;
use crate::domain::clock::Clock;
use crate::domain::time::{InvalidTimestamp, Timestamp};
use crate::features::email::link_mail::{self, REVERSE_SHARE_INVITES};
use crate::features::files::delete::{
    remove_files_in_tx, DeleteError, DoomedFile, DELETE_BATCH_ROWS,
};
use crate::features::folders::delete::remove_folders_in_tx;
use crate::features::folders::visibility::folder_hidden_sql;
use crate::features::quota::service::QuotaService;
use crate::features::reverse_shares::model::{reverse_share_active_sql, ReverseShareId};
use crate::features::reverse_shares::reaper::purge_link;
use crate::features::reverse_shares::repo as links;
use crate::features::reverse_shares::ReverseShareError;
use crate::features::shares::share_active_sql;
use crate::features::transfers::cancel::{close_live_session, Closing};
use crate::features::transfers::error::TransferError;
use crate::features::transfers::model::TransferSessionId;
use crate::infra::db::{DbError, DbPools, WriteTx};
use crate::infra::http::pagination::WireBytes;
use crate::infra::jobs::claim::enqueue;
use crate::infra::jobs::{DedupKey, InvalidDedupKey, JobKind, JobPayload, JobsError, NewJob};
use crate::storage::lifecycle::{tombstone, DeletionReason, LifecycleError, StorageObjectId};

use super::error::UserError;
use super::model::UserId;

/// Deleted users read at a time.
const USERS_PER_PAGE: i64 = 20;
/// Batches of files, and of folders, one pass removes per user.
const BATCHES_PER_USER: u32 = 40;
const DEDUP_PREFIX: &str = "user-del:";

/// Why a user cannot be deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum UserDeletionBlocker {
    /// The administrator who asks is the user.
    OwnAccount,
    /// The only active administrator.
    LastAdmin,
}

/// What deleting a user removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserDeletionImpact {
    #[schema(required = true)]
    pub blocker: Option<UserDeletionBlocker>,
    /// Files in My Files.
    #[schema(minimum = 0)]
    pub files: u64,
    pub file_bytes: WireBytes,
    #[schema(minimum = 0)]
    pub folders: u64,
    #[schema(minimum = 0)]
    pub received_files: u64,
    pub received_bytes: WireBytes,
    #[schema(minimum = 0)]
    pub shares: u64,
    /// Shares that open for visitors now; none while the account is inactive.
    #[schema(minimum = 0)]
    pub active_shares: u64,
    #[schema(minimum = 0)]
    pub receive_links: u64,
    /// Receive links that take files now; none while the account is inactive.
    #[schema(minimum = 0)]
    pub active_receive_links: u64,
    /// Invitations the user sent that are still open; they stop working.
    #[schema(minimum = 0)]
    pub pending_invites: u64,
}

// `?1` is the user, `?2` now.
const IMPACT: &str = concat!(
    "SELECT \
       (SELECT COUNT(*) FROM files f WHERE f.owner_id = u.id AND NOT ",
    folder_hidden_sql!("f.folder_id", "f.owner_id"),
    ") AS files, \
       (SELECT COALESCE(SUM(f.size_bytes), 0) FROM files f WHERE f.owner_id = u.id AND NOT ",
    folder_hidden_sql!("f.folder_id", "f.owner_id"),
    ") AS file_bytes, \
       (SELECT COUNT(*) FROM folders d WHERE d.owner_id = u.id AND NOT ",
    folder_hidden_sql!("d.id", "d.owner_id"),
    ") AS folders, \
       (SELECT COUNT(*) FROM received_files r WHERE r.owner_id = u.id) AS received_files, \
       (SELECT COALESCE(SUM(r.size_bytes), 0) FROM received_files r WHERE r.owner_id = u.id) \
          AS received_bytes, \
       (SELECT COUNT(*) FROM shares s WHERE s.owner_id = u.id) AS shares, \
       (SELECT COUNT(*) FROM shares s WHERE s.owner_id = u.id AND u.is_active = 1 AND ",
    share_active_sql!("s", "?2"),
    ") AS active_shares, \
       (SELECT COUNT(*) FROM reverse_shares rs WHERE rs.owner_id = u.id \
          AND (rs.suspended_reason IS NULL OR rs.suspended_reason <> 'deleting')) \
          AS receive_links, \
       (SELECT COUNT(*) FROM reverse_shares rs WHERE rs.owner_id = u.id AND u.is_active = 1 AND ",
    reverse_share_active_sql!("rs", "?2"),
    ") AS active_receive_links, \
       (SELECT COUNT(*) FROM invites i WHERE i.created_by = u.id AND i.state = 'pending' \
          AND i.expires_at > ?2) AS pending_invites \
     FROM users u WHERE u.id = ?1 AND u.deletion_requested_at IS NULL"
);

const LINKS: &str = "SELECT id FROM reverse_shares WHERE owner_id = ?1 ORDER BY id";

const CANCEL_INVITE_MAIL: &str = "UPDATE email_outbox
    SET state = 'canceled', updated_at = ?2,
        token_ciphertext = NULL, token_nonce = NULL, key_version = NULL
    WHERE state IN ('pending', 'sending')
      AND batch_key IN (SELECT 'invite:' || id FROM invites WHERE created_by = ?1)";

/// Rows about the account itself. Invitations the user accepted go too: an
/// accepted invitation always names its account.
const PERSONAL_ROWS: [&str; 12] = [
    "DELETE FROM shares WHERE owner_id = ?1",
    "DELETE FROM invites WHERE created_by = ?1 OR accepted_user_id = ?1",
    "DELETE FROM folder_deletions WHERE owner_id = ?1",
    "DELETE FROM password_reset_tokens WHERE user_id = ?1",
    "DELETE FROM email_verifications WHERE user_id = ?1",
    "DELETE FROM oauth_auth_requests WHERE link_user_id = ?1",
    "DELETE FROM identity_links WHERE user_id = ?1",
    "DELETE FROM totp_backup_codes WHERE user_id = ?1",
    "DELETE FROM totp_secrets WHERE user_id = ?1",
    "DELETE FROM account_lockouts WHERE user_id = ?1",
    "DELETE FROM login_attempts WHERE user_id = ?1",
    "DELETE FROM user_preferences WHERE user_id = ?1",
];

const CLOSE_ACCOUNT: &str = "UPDATE users
    SET deletion_requested_at = ?2, role = 'user', is_active = 0,
        deactivated_at = COALESCE(deactivated_at, ?2), deactivated_by = ?3,
        username = ?4, username_normalized = ?4, email = ?5, email_normalized = ?5,
        email_verified_at = NULL, pending_email = NULL, pending_email_normalized = NULL,
        first_name = '', last_name = '', password_hash = NULL, password_updated_at = NULL,
        totp_enabled = 0, updated_at = ?2
    WHERE id = ?1 AND deletion_requested_at IS NULL";

const DELETED_USERS: &str = "SELECT id FROM users
    WHERE deletion_requested_at IS NOT NULL AND id > ?1
    ORDER BY id LIMIT ?2";

const LIVE_TRANSFERS: &str = "SELECT id FROM transfer_sessions
    WHERE user_id = ?1 AND state IN ('created','uploading','finalizing','failed')";

const FILES: &str = "SELECT id, storage_object_id, size_bytes FROM files
    WHERE owner_id = ?1 ORDER BY id LIMIT ?2";

const FOLDERS: &str = "SELECT id, depth FROM folders
    WHERE owner_id = ?1 ORDER BY depth DESC, id LIMIT ?2";

const AVATAR: &str = "SELECT avatar_storage_object_id FROM users WHERE id = ?1";

const DETACH_AVATAR: &str = "UPDATE users SET avatar_storage_object_id = NULL WHERE id = ?1";

/// Transfer history is kept for a while and refers to its owner.
const DROP_USER: &str = "DELETE FROM users
    WHERE id = ?1 AND deletion_requested_at IS NOT NULL
      AND avatar_storage_object_id IS NULL
      AND NOT EXISTS (SELECT 1 FROM files WHERE owner_id = ?1)
      AND NOT EXISTS (SELECT 1 FROM folders WHERE owner_id = ?1)
      AND NOT EXISTS (SELECT 1 FROM shares WHERE owner_id = ?1)
      AND NOT EXISTS (SELECT 1 FROM received_files WHERE owner_id = ?1)
      AND NOT EXISTS (SELECT 1 FROM reverse_shares WHERE owner_id = ?1)
      AND NOT EXISTS (SELECT 1 FROM transfer_sessions WHERE user_id = ?1)
      AND NOT EXISTS (SELECT 1 FROM quota_reservations WHERE user_id = ?1)
      AND NOT EXISTS (SELECT 1 FROM tus_uploads WHERE owner_user_id = ?1)
      AND NOT EXISTS (SELECT 1 FROM s3_multipart_uploads WHERE owner_user_id = ?1)";

#[derive(Debug)]
pub enum UserDeletionError {
    User(UserError),
    Files(DeleteError),
    Links(ReverseShareError),
    Transfers(TransferError),
    Lifecycle(LifecycleError),
    Jobs(JobsError),
    Db(DbError),
    Time(InvalidTimestamp),
}

impl UserDeletionError {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::User(error) => error.kind(),
            Self::Files(error) => error.kind(),
            Self::Links(error) => error.kind(),
            Self::Transfers(error) => error.kind(),
            Self::Lifecycle(error) => error.kind(),
            Self::Jobs(error) => error.kind(),
            Self::Db(error) => error.kind().as_str(),
            Self::Time(_) => "user_deletion_time_out_of_range",
        }
    }
}

impl fmt::Display for UserDeletionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "user deletion failed: {}", self.kind())
    }
}

impl std::error::Error for UserDeletionError {}

macro_rules! from_error {
    ($($variant:ident($source:ty)),+ $(,)?) => {
        $(impl From<$source> for UserDeletionError {
            fn from(error: $source) -> Self {
                Self::$variant(error)
            }
        })+
    };
}

from_error!(
    User(UserError),
    Files(DeleteError),
    Links(ReverseShareError),
    Transfers(TransferError),
    Lifecycle(LifecycleError),
    Jobs(JobsError),
    Db(DbError),
    Time(InvalidTimestamp),
);

impl From<sqlx::Error> for UserDeletionError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::from(error))
    }
}

impl From<InvalidDedupKey> for UserDeletionError {
    fn from(error: InvalidDedupKey) -> Self {
        Self::Jobs(JobsError::from(error))
    }
}

const fn invariant(column: &'static str) -> UserDeletionError {
    UserDeletionError::User(UserError::RepositoryInvariant { column })
}

/// `None` when there is no such user. The blocker is left for the caller.
pub async fn impact<'e, E>(
    executor: E,
    id: UserId,
    now: Timestamp,
) -> Result<Option<UserDeletionImpact>, UserDeletionError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query(IMPACT)
        .bind(id.to_string())
        .bind(now.to_string())
        .fetch_optional(executor)
        .await?;
    row.map(|row| {
        Ok(UserDeletionImpact {
            blocker: None,
            files: count(&row, "files")?,
            file_bytes: bytes(&row, "file_bytes")?,
            folders: count(&row, "folders")?,
            received_files: count(&row, "received_files")?,
            received_bytes: bytes(&row, "received_bytes")?,
            shares: count(&row, "shares")?,
            active_shares: count(&row, "active_shares")?,
            receive_links: count(&row, "receive_links")?,
            active_receive_links: count(&row, "active_receive_links")?,
            pending_invites: count(&row, "pending_invites")?,
        })
    })
    .transpose()
}

fn count(row: &SqliteRow, column: &'static str) -> Result<u64, UserDeletionError> {
    let value: i64 = row.try_get(column).map_err(|_| invariant(column))?;
    u64::try_from(value).map_err(|_| invariant(column))
}

fn bytes(row: &SqliteRow, column: &'static str) -> Result<WireBytes, UserDeletionError> {
    let value: i64 = row.try_get(column).map_err(|_| invariant(column))?;
    let size = ByteSize::try_from(value).map_err(|_| invariant(column))?;
    Ok(WireBytes::clamped(size).0)
}

/// Closes the account in the caller's transaction and queues the pass that
/// removes what it stored. Sessions and trusted devices are the caller's part.
pub async fn close_account(
    tx: &mut WriteTx<'_>,
    clock: &dyn Clock,
    id: UserId,
    by: UserId,
    now: Timestamp,
) -> Result<(), UserDeletionError> {
    let user = id.to_string();
    link_mail::cancel_owner_queued(tx.executor(), id, now).await?;
    for link in owned_links(tx.executor(), &user).await? {
        links::mark_deleting(tx.executor(), id, link, now).await?;
        REVERSE_SHARE_INVITES
            .delete_all(tx.executor(), &link.to_string())
            .await?;
        links::invalidate_sessions(tx.executor(), link, now).await?;
    }
    sqlx::query(CANCEL_INVITE_MAIL)
        .bind(&user)
        .bind(now.to_string())
        .execute(tx.executor())
        .await?;
    for statement in PERSONAL_ROWS {
        sqlx::query(statement)
            .bind(&user)
            .execute(tx.executor())
            .await?;
    }
    let closed = sqlx::query(CLOSE_ACCOUNT)
        .bind(&user)
        .bind(now.to_string())
        .bind(by.to_string())
        .bind(format!("deleted-{user}"))
        .bind(format!("deleted-{user}@deleted.invalid"))
        .execute(tx.executor())
        .await?
        .rows_affected();
    if closed != 1 {
        return Err(UserError::NotFound.into());
    }
    let key = DedupKey::new(format!("{DEDUP_PREFIX}{user}"))?;
    let job = NewJob::new(JobKind::TusExpireStale, JobPayload::empty()).dedup_key(key);
    enqueue(tx, clock, &job).await?;
    Ok(())
}

async fn owned_links(
    connection: &mut SqliteConnection,
    user: &str,
) -> Result<Vec<ReverseShareId>, UserDeletionError> {
    let ids: Vec<String> = sqlx::query_scalar(LINKS)
        .bind(user)
        .fetch_all(connection)
        .await?;
    ids.iter()
        .map(|id| id.parse().map_err(|_| invariant("reverse_share_id")))
        .collect()
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct UserDeletionReport {
    pub files: u64,
    pub folders: u64,
    pub users_removed: u64,
    pub errors: u64,
    pub more: bool,
}

/// Removes what deleted users stored, in small transactions.
pub async fn run_pass(
    pools: &DbPools,
    clock: &dyn Clock,
    quota: &QuotaService,
) -> Result<UserDeletionReport, UserDeletionError> {
    let mut report = UserDeletionReport::default();
    let mut after = String::new();
    loop {
        let ids: Vec<String> = sqlx::query_scalar(DELETED_USERS)
            .bind(&after)
            .bind(USERS_PER_PAGE)
            .fetch_all(pools.reader().executor())
            .await?;
        let Some(last) = ids.last() else {
            return Ok(report);
        };
        after.clone_from(last);
        for id in &ids {
            let id: UserId = id.parse().map_err(|_| invariant("id"))?;
            match remove_content(pools, clock, quota, id, &mut report).await {
                Ok(true) => report.users_removed += 1,
                Ok(false) => {}
                Err(error) => {
                    report.errors += 1;
                    tracing::warn!(
                        error_kind = error.kind(),
                        "what a deleted user stored could not be removed; the next pass retries"
                    );
                }
            }
        }
    }
}

/// One user's share of a pass; `true` once the user row is gone as well.
async fn remove_content(
    pools: &DbPools,
    clock: &dyn Clock,
    quota: &QuotaService,
    id: UserId,
    report: &mut UserDeletionReport,
) -> Result<bool, UserDeletionError> {
    let user = id.to_string();
    let owned = pools
        .write_tx(clock, "users.delete_links", async |tx| {
            owned_links(tx.executor(), &user).await
        })
        .await?;
    end_transfers(pools, clock, quota, &user, &owned).await?;
    for link in owned {
        purge_link(pools, clock, id, link).await?;
    }
    if !remove_files(pools, clock, id, report).await?
        || !remove_folders(pools, clock, id, report).await?
    {
        report.more = true;
        return Ok(false);
    }
    pools
        .write_tx(clock, "users.delete_finish", async |tx| {
            let avatar: Option<String> = sqlx::query_scalar(AVATAR)
                .bind(&user)
                .fetch_one(tx.executor())
                .await?;
            if let Some(avatar) = avatar {
                let avatar: StorageObjectId = avatar
                    .parse()
                    .map_err(|_| invariant("avatar_storage_object_id"))?;
                sqlx::query(DETACH_AVATAR)
                    .bind(&user)
                    .execute(tx.executor())
                    .await?;
                tombstone(tx, clock, &[avatar], DeletionReason::UserDeleted).await?;
            }
            let dropped = sqlx::query(DROP_USER)
                .bind(&user)
                .execute(tx.executor())
                .await?
                .rows_affected();
            Ok(dropped == 1)
        })
        .await
}

/// Ends every upload still running for the user or one of their links.
async fn end_transfers(
    pools: &DbPools,
    clock: &dyn Clock,
    quota: &QuotaService,
    user: &str,
    owned: &[ReverseShareId],
) -> Result<(), UserDeletionError> {
    let live = pools
        .write_tx(clock, "users.delete_transfers", async |tx| {
            let mut live: Vec<String> = sqlx::query_scalar(LIVE_TRANSFERS)
                .bind(user)
                .fetch_all(tx.executor())
                .await?;
            for link in owned {
                live.extend(links::live_transfer_sessions(tx.executor(), *link).await?);
            }
            Ok::<_, UserDeletionError>(live)
        })
        .await?;
    let now = Timestamp::try_from(clock.now())?;
    for session in live {
        let session: TransferSessionId = session
            .parse()
            .map_err(|_| invariant("transfer_session_id"))?;
        pools
            .write_tx(clock, "users.delete_cancel", async |tx| {
                close_live_session(tx, clock, quota, session, Closing::Withdrawn, now).await
            })
            .await?;
    }
    Ok(())
}

/// `true` when no file is left.
async fn remove_files(
    pools: &DbPools,
    clock: &dyn Clock,
    id: UserId,
    report: &mut UserDeletionReport,
) -> Result<bool, UserDeletionError> {
    let now = Timestamp::try_from(clock.now())?;
    for _ in 0..BATCHES_PER_USER {
        let removed = pools
            .write_tx(clock, "users.delete_files", async |tx| {
                let rows = sqlx::query(FILES)
                    .bind(id.to_string())
                    .bind(batch_limit())
                    .fetch_all(tx.executor())
                    .await?;
                let files = rows
                    .iter()
                    .map(DoomedFile::from_row)
                    .collect::<Result<Vec<_>, _>>()?;
                remove_files_in_tx(tx, clock, id, &files, DeletionReason::UserDeleted, now).await?;
                Ok::<_, UserDeletionError>(files.len())
            })
            .await?;
        report.files += removed as u64;
        if removed < DELETE_BATCH_ROWS {
            return Ok(true);
        }
        tokio::task::yield_now().await;
    }
    Ok(false)
}

/// `true` when no folder is left. Deepest first, so a parent never goes
/// before what it holds.
async fn remove_folders(
    pools: &DbPools,
    clock: &dyn Clock,
    id: UserId,
    report: &mut UserDeletionReport,
) -> Result<bool, UserDeletionError> {
    let now = Timestamp::try_from(clock.now())?;
    for _ in 0..BATCHES_PER_USER {
        let removed = pools
            .write_tx(clock, "users.delete_folders", async |tx| {
                let folders: Vec<(String, i64)> = sqlx::query_as(FOLDERS)
                    .bind(id.to_string())
                    .bind(batch_limit())
                    .fetch_all(tx.executor())
                    .await?;
                if !folders.is_empty() {
                    remove_folders_in_tx(tx, id, &folders, now).await?;
                }
                Ok::<_, UserDeletionError>(folders.len())
            })
            .await?;
        report.folders += removed as u64;
        if removed < DELETE_BATCH_ROWS {
            return Ok(true);
        }
        tokio::task::yield_now().await;
    }
    Ok(false)
}

fn batch_limit() -> i64 {
    i64::try_from(DELETE_BATCH_ROWS).unwrap_or(i64::MAX)
}
