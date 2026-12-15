//! Rules every file entering through a reverse share must pass. They run
//! when an upload is admitted and again, inside the committing transaction,
//! when it is finalized: the link may have changed in between.

use time::Duration;

use crate::domain::bytes::ByteSize;
use crate::domain::clock::Clock;
use crate::domain::mime::ResolvedMime;
use crate::domain::relative_path::DirectoryPath;
use crate::domain::time::Timestamp;
use crate::features::files::naming_insert::{Attempt, NameAttempts, NameNamespace};
use crate::features::users::model::UserId;
use crate::infra::db::WriteTx;
use crate::storage::lifecycle::StorageObjectId;

use super::error::{LinkLimit, ReverseShareError};
use super::model::{extension_allowed, ReceivedFileId, ReverseShareRecord, UploadSessionId};
use super::repo::{self, LinkUsage};

/// The link takes uploads right now: active, not suspended or being deleted,
/// not expired, and its owner's account is active.
pub fn ensure_open(
    record: &ReverseShareRecord,
    owner_active: bool,
    now: Timestamp,
) -> Result<(), ReverseShareError> {
    if !owner_active || !record.is_active || record.suspended_reason.is_some() {
        return Err(ReverseShareError::Inactive);
    }
    if record.expires_at.is_some_and(|at| at <= now) {
        return Err(ReverseShareError::Expired);
    }
    Ok(())
}

/// The lower of the link's own limit and the instance limit.
pub fn effective_max_size(record: &ReverseShareRecord, instance: Option<ByteSize>) -> Option<u64> {
    let own = record
        .max_file_size_bytes
        .and_then(|bytes| u64::try_from(bytes).ok());
    match (own, instance.map(ByteSize::get)) {
        (Some(own), Some(instance)) => Some(own.min(instance)),
        (own, instance) => own.or(instance),
    }
}

pub fn check_size(limit: Option<u64>, size: u64) -> Result<(), ReverseShareError> {
    match limit {
        Some(limit) if size > limit => Err(ReverseShareError::FileTooLarge { limit }),
        _ => Ok(()),
    }
}

/// Refuses when `count` more files, or `bytes` more bytes, would not fit
/// next to what the link already holds or has promised (`usage`).
pub fn check_room(
    record: &ReverseShareRecord,
    usage: LinkUsage,
    count: i64,
    bytes: i64,
) -> Result<(), ReverseShareError> {
    if let Some(max) = record.max_files {
        if usage.files.saturating_add(count) > max {
            return Err(ReverseShareError::LimitReached {
                limit: LinkLimit::Files,
            });
        }
    }
    if let Some(max) = record.max_total_bytes {
        if usage.bytes.saturating_add(bytes) > max {
            return Err(ReverseShareError::LimitReached {
                limit: LinkLimit::TotalBytes,
            });
        }
    }
    Ok(())
}

/// Bytes the link still accepts, never negative; `None` without a limit.
pub fn remaining_bytes(record: &ReverseShareRecord, usage: LinkUsage) -> Option<i64> {
    record
        .max_total_bytes
        .map(|max| max.saturating_sub(usage.bytes).max(0))
}

pub struct ReceivedInsert<'a> {
    pub owner: UserId,
    pub record: &'a ReverseShareRecord,
    pub upload_session: UploadSessionId,
    pub object: StorageObjectId,
    pub requested_name: &'a str,
    /// The folder the file was in below the uploader's upload root; empty
    /// for a file sent on its own.
    pub directory: &'a DirectoryPath,
    pub size: ByteSize,
    pub mime: &'a ResolvedMime,
    pub uploader_name: Option<&'a str>,
    pub uploader_email: Option<&'a str>,
    pub uploader_ip: Option<&'a str>,
    pub description: Option<&'a str>,
    pub retention_days: Option<u32>,
    pub now: Timestamp,
}

/// The directory in the form names are compared in, `/`-separated.
pub fn normalized_directory(directory: &DirectoryPath) -> String {
    directory
        .segments()
        .iter()
        .map(crate::domain::naming::NameCandidate::normalized)
        .collect::<Vec<_>>()
        .join("/")
}

/// Stores the received-file row under a name unique within its directory of the link, checks
/// the extension of the name actually stored, and moves the link and
/// upload-session counters. The caller's transaction holds the object row.
pub async fn insert_received(
    tx: &mut WriteTx<'_>,
    clock: &dyn Clock,
    row: &ReceivedInsert<'_>,
) -> Result<(ReceivedFileId, String), ReverseShareError> {
    let id = ReceivedFileId::generate(clock);
    let mut names = NameAttempts::parse(row.requested_name)
        .map_err(|_| ReverseShareError::invalid(&["name"]))?;
    let expires_at = row
        .retention_days
        .map(|days| {
            row.now
                .get()
                .checked_add(Duration::days(i64::from(days)))
                .and_then(|at| Timestamp::try_from(at).ok())
                .unwrap_or(Timestamp::MAX)
        })
        .map(|at| at.to_string());
    let sql = format!(
        "INSERT INTO received_files (id, owner_id, reverse_share_id, upload_session_id,
            storage_object_id, name, name_normalized, extension, description, size_bytes,
            mime_type, mime_source, uploader_name, uploader_email, uploader_ip, received_at,
            updated_at, expires_at, directory, directory_normalized)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?16, ?17,
            ?18, ?19) {}",
        NameNamespace::ReceivedFiles.conflict_clause()
    );
    let directory = row.directory.joined();
    let directory_normalized = normalized_directory(row.directory);
    let allowed = row.record.allowed_extensions.as_deref();
    loop {
        let candidate = names
            .next_candidate()
            .map_err(|_| ReverseShareError::invalid(&["name"]))?;
        if !extension_allowed(allowed, &candidate) {
            return Err(ReverseShareError::FileTypeNotAllowed);
        }
        let result = sqlx::query(crate::infra::db::composed_sql(&sql))
            .bind(id.to_string())
            .bind(row.owner.to_string())
            .bind(row.record.id.to_string())
            .bind(row.upload_session.to_string())
            .bind(row.object.to_string())
            .bind(candidate.display())
            .bind(candidate.normalized())
            .bind(candidate.extension())
            .bind(row.description)
            .bind(row.size.to_i64())
            .bind(row.mime.essence())
            .bind(row.mime.source().as_str())
            .bind(row.uploader_name)
            .bind(row.uploader_email)
            .bind(row.uploader_ip)
            .bind(row.now.to_string())
            .bind(expires_at.as_deref())
            .bind(&directory)
            .bind(&directory_normalized)
            .execute(tx.executor())
            .await?;
        if let Attempt::Stored(()) = Attempt::from_insert(&result) {
            let record_id = row.record.id.to_string();
            repo::add_received(tx.executor(), &record_id, row.size.to_i64()).await?;
            repo::session_uploaded(
                tx.executor(),
                row.upload_session,
                row.size.to_i64(),
                row.now,
            )
            .await?;
            return Ok((id, candidate.display().to_owned()));
        }
    }
}
