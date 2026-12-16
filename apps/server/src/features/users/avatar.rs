//! Profile pictures imported from an identity provider.
//!
//! A sign-in through a provider that sends a picture queues
//! `avatar.fetch_external`. The job fetches the picture with the public-only
//! client, keeps it only when it is a PNG, JPEG or WebP within the branding
//! image limits, stores it and makes it the user's avatar; the previous
//! picture is tombstoned. `GET /api/v1/profile/avatar` serves it to its owner.

use std::fmt;
use std::sync::Arc;

use axum::body::Bytes;
use http::{HeaderMap, HeaderValue};
use serde::Deserialize;
use sqlx::Row;
use tokio::io::AsyncReadExt;

use crate::domain::clock::Clock;
use crate::domain::time::{InvalidTimestamp, Timestamp};
use crate::features::branding::image::{inspect, ImageType, MAX_IMAGE_BYTES};
use crate::features::identity_providers::http_client::{FetchFailure, ProviderHttpClient};
use crate::infra::crypto::hash::sha256_hex;
use crate::infra::db::{DbError, DbPools};
use crate::infra::http::etag::{matches_validator, weak_etag};
use crate::infra::jobs::{ClaimedJob, Idempotency, JobKind, NonRetryable, Registry};
use crate::storage::error::StorageError;
use crate::storage::key::{BrandingKind, KeyNamespace, ObjectKey};
use crate::storage::lifecycle::{
    tombstone, tombstone_uncommitted, DeletionReason, LifecycleError, PlacedObject, StorageObjectId,
};
use crate::storage::provider::{ObjectBody, PutHint, StorageProvider};

/// A picture is fetched again at most once a day, however often the user signs in.
pub const REFRESH_AFTER: time::Duration = time::Duration::DAY;

const STORE_TRANSACTION: &str = "avatar.store";
const RELEASE_TRANSACTION: &str = "avatar.release";

const SELECT_LINK: &str = "SELECT l.avatar_fetched_at FROM identity_links l
                            JOIN users u ON u.id = l.user_id
                           WHERE l.id = ?1 AND l.user_id = ?2
                             AND l.state = 'active' AND u.is_active = 1";

const SELECT_CURRENT: &str = "SELECT o.id, o.object_key, o.checksum FROM users u
                                JOIN storage_objects o ON o.id = u.avatar_storage_object_id
                               WHERE u.id = ?1 AND o.state = 'active'";

const SELECT_PREVIOUS: &str = "SELECT avatar_storage_object_id FROM users WHERE id = ?1";

const INSERT_OBJECT: &str = "INSERT INTO storage_objects (id, object_key, provider, size_bytes,
                                 checksum, checksum_algo, state, refcount, created_at, updated_at,
                                 finalized_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, 'sha256', 'active', 1, ?6, ?6, ?6)";

const SET_AVATAR: &str =
    "UPDATE users SET avatar_storage_object_id = ?2, updated_at = ?3 WHERE id = ?1";

const MARK_FETCHED: &str = "UPDATE identity_links SET avatar_fetched_at = ?2 WHERE id = ?1";

#[derive(Debug)]
pub enum AvatarError {
    Db(DbError),
    Storage(StorageError),
    Lifecycle(LifecycleError),
    Time(InvalidTimestamp),
    SizeOutOfRange,
}

impl AvatarError {
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Db(error) => error.kind().as_str(),
            Self::Storage(_) => "avatar_storage_failed",
            Self::Lifecycle(error) => error.kind(),
            Self::Time(_) => "avatar_time_out_of_range",
            Self::SizeOutOfRange => "avatar_size_out_of_range",
        }
    }
}

impl fmt::Display for AvatarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Db(error) => write!(f, "avatar database operation failed: {error}"),
            Self::Storage(error) => write!(f, "avatar object could not be stored: {error}"),
            Self::Lifecycle(error) => write!(f, "avatar object lifecycle failed: {error}"),
            Self::Time(error) => write!(f, "the server clock is out of range: {error}"),
            Self::SizeOutOfRange => f.write_str("the picture size exceeds the database range"),
        }
    }
}

impl std::error::Error for AvatarError {}

impl From<DbError> for AvatarError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for AvatarError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::from(error))
    }
}

impl From<StorageError> for AvatarError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error)
    }
}

impl From<LifecycleError> for AvatarError {
    fn from(error: LifecycleError) -> Self {
        Self::Lifecycle(error)
    }
}

impl From<InvalidTimestamp> for AvatarError {
    fn from(error: InvalidTimestamp) -> Self {
        Self::Time(error)
    }
}

/// What a sign-in queued: the user, the identity link it came through and
/// the picture address the provider sent.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportRequest {
    user_id: String,
    identity_link_id: String,
    url: String,
}

/// What `store` did with a fetched picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stored {
    /// The picture is now the user's avatar.
    Replaced,
    /// The picture is the avatar already; only the fetch time moved.
    Unchanged,
    /// The user or the link is gone or inactive; nothing was kept.
    Skipped,
}

pub enum AvatarBody {
    NotModified,
    Bytes(Bytes),
}

pub struct AvatarImage {
    pub etag: HeaderValue,
    pub content_type: HeaderValue,
    pub body: AvatarBody,
}

#[derive(Clone)]
pub struct AvatarService {
    pools: DbPools,
    clock: Arc<dyn Clock>,
    storage: Arc<dyn StorageProvider>,
    client: ProviderHttpClient,
}

impl fmt::Debug for AvatarService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AvatarService").finish_non_exhaustive()
    }
}

impl AvatarService {
    pub fn new(pools: DbPools, clock: Arc<dyn Clock>, storage: Arc<dyn StorageProvider>) -> Self {
        Self {
            pools,
            clock,
            storage,
            client: ProviderHttpClient::with_response_limit(MAX_IMAGE_BYTES),
        }
    }

    async fn import(&self, job: &ClaimedJob) -> anyhow::Result<()> {
        let request: ImportRequest = serde_json::from_value(job.payload().clone())
            .map_err(|_| NonRetryable::new("AVATAR_PAYLOAD_INVALID"))?;
        if !self.due(&request).await? {
            return Ok(());
        }
        let body = match self.client.public_document(&request.url).await {
            Ok(document) => document.body,
            Err(failure) => {
                tracing::warn!(
                    reason = failure.code(),
                    "a profile picture from an identity provider could not be fetched"
                );
                return Err(if retryable(failure) {
                    anyhow::anyhow!("avatar fetch failed: {}", failure.code())
                } else {
                    NonRetryable::new("AVATAR_FETCH_REFUSED").into()
                });
            }
        };
        let Some(kind) = ImageType::sniff(&body) else {
            return Err(NonRetryable::new("AVATAR_IMAGE_INVALID").into());
        };
        if inspect(kind, &body).is_err() {
            return Err(NonRetryable::new("AVATAR_IMAGE_INVALID").into());
        }
        self.store(&request.user_id, &request.identity_link_id, &body)
            .await?;
        Ok(())
    }

    async fn due(&self, request: &ImportRequest) -> Result<bool, AvatarError> {
        let row = sqlx::query(SELECT_LINK)
            .bind(&request.identity_link_id)
            .bind(&request.user_id)
            .fetch_optional(self.pools.reader().executor())
            .await?;
        let Some(row) = row else {
            return Ok(false);
        };
        let fetched_at: Option<String> = row.try_get("avatar_fetched_at")?;
        let Some(fetched_at) = fetched_at.and_then(|text| text.parse::<Timestamp>().ok()) else {
            return Ok(true);
        };
        let now = Timestamp::try_from(self.clock.now())?;
        Ok(now.get() - fetched_at.get() >= REFRESH_AFTER)
    }

    /// Makes `bytes` (an inspected image) the user's avatar.
    pub async fn store(
        &self,
        user_id: &str,
        link_id: &str,
        bytes: &Bytes,
    ) -> Result<Stored, AvatarError> {
        let checksum = sha256_hex(bytes);
        let now = Timestamp::try_from(self.clock.now())?.to_string();
        if self.current_checksum(user_id).await?.as_deref() == Some(checksum.as_str()) {
            self.pools
                .write_tx(self.clock.as_ref(), STORE_TRANSACTION, async |tx| {
                    sqlx::query(MARK_FETCHED)
                        .bind(link_id)
                        .bind(&now)
                        .execute(tx.executor())
                        .await?;
                    Ok::<(), AvatarError>(())
                })
                .await?;
            return Ok(Stored::Unchanged);
        }

        let size = u64::try_from(bytes.len()).map_err(|_| AvatarError::SizeOutOfRange)?;
        let size_column = i64::try_from(size).map_err(|_| AvatarError::SizeOutOfRange)?;
        let id = StorageObjectId::generate(self.clock.as_ref());
        let key = ObjectKey::allocate(KeyNamespace::Branding(BrandingKind::Avatar));
        let body: ObjectBody = Box::pin(std::io::Cursor::new(bytes.clone()));
        let hint = PutHint {
            declared_len: Some(size),
            content_type: None,
        };
        if let Err(error) = self.storage.put_stream(&key, body, hint).await {
            self.release(id, &key, None).await;
            return Err(error.into());
        }

        let provider = self.storage.describe().provider;
        let committed = self
            .pools
            .write_tx(self.clock.as_ref(), STORE_TRANSACTION, async |tx| {
                let live = sqlx::query(SELECT_LINK)
                    .bind(link_id)
                    .bind(user_id)
                    .fetch_optional(tx.executor())
                    .await?;
                if live.is_none() {
                    return Ok::<Stored, AvatarError>(Stored::Skipped);
                }
                let previous: Option<String> = sqlx::query_scalar(SELECT_PREVIOUS)
                    .bind(user_id)
                    .fetch_one(tx.executor())
                    .await?;
                sqlx::query(INSERT_OBJECT)
                    .bind(id.to_string())
                    .bind(key.as_str())
                    .bind(provider.as_str())
                    .bind(size_column)
                    .bind(checksum.as_str())
                    .bind(&now)
                    .execute(tx.executor())
                    .await?;
                sqlx::query(SET_AVATAR)
                    .bind(user_id)
                    .bind(id.to_string())
                    .bind(&now)
                    .execute(tx.executor())
                    .await?;
                sqlx::query(MARK_FETCHED)
                    .bind(link_id)
                    .bind(&now)
                    .execute(tx.executor())
                    .await?;
                if let Some(previous) = previous {
                    let previous: StorageObjectId = previous
                        .parse()
                        .map_err(|_| LifecycleError::CorruptRow("avatar_storage_object_id"))?;
                    tombstone(
                        tx,
                        self.clock.as_ref(),
                        &[previous],
                        DeletionReason::AvatarReplaced,
                    )
                    .await?;
                }
                Ok(Stored::Replaced)
            })
            .await;
        match committed {
            Ok(Stored::Replaced) => Ok(Stored::Replaced),
            Ok(other) => {
                self.release(id, &key, Some(size)).await;
                Ok(other)
            }
            Err(error) => {
                self.release(id, &key, Some(size)).await;
                Err(error)
            }
        }
    }

    async fn current_checksum(&self, user_id: &str) -> Result<Option<String>, AvatarError> {
        let row = sqlx::query(SELECT_CURRENT)
            .bind(user_id)
            .fetch_optional(self.pools.reader().executor())
            .await?;
        Ok(row.map(|row| row.try_get("checksum")).transpose()?)
    }

    /// The user's avatar, `None` when there is none.
    pub async fn open(
        &self,
        user_id: &str,
        request_headers: &HeaderMap,
    ) -> Result<Option<AvatarImage>, AvatarError> {
        let row = sqlx::query(SELECT_CURRENT)
            .bind(user_id)
            .fetch_optional(self.pools.reader().executor())
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let object_id: String = row.try_get("id")?;
        let object_key: String = row.try_get("object_key")?;
        let etag = weak_etag(object_id.as_bytes());
        let key = ObjectKey::parse(&object_key).map_err(|_| StorageError::InvalidKey)?;
        let (stat, body) = self.storage.open_read(&key).await?;
        let cap = u64::try_from(MAX_IMAGE_BYTES).unwrap_or(u64::MAX);
        if stat.size > cap {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        let read = body.take(cap).read_to_end(&mut bytes).await;
        read.map_err(StorageError::from)?;
        let Some(kind) = ImageType::sniff(&bytes) else {
            return Ok(None);
        };
        let content_type = HeaderValue::from_static(kind.mime());
        if matches_validator(request_headers, &etag) {
            return Ok(Some(AvatarImage {
                etag,
                content_type,
                body: AvatarBody::NotModified,
            }));
        }
        Ok(Some(AvatarImage {
            etag,
            content_type,
            body: AvatarBody::Bytes(Bytes::from(bytes)),
        }))
    }

    // An object written before a failed or skipped commit is tombstoned and
    // queued for deletion, so no fetched byte outlives the job.
    async fn release(&self, id: StorageObjectId, key: &ObjectKey, size: Option<u64>) {
        let provider = self.storage.describe().provider;
        let released = self
            .pools
            .write_tx(self.clock.as_ref(), RELEASE_TRANSACTION, async |tx| {
                let object = PlacedObject {
                    id,
                    key,
                    provider,
                    measured_size: size,
                };
                tombstone_uncommitted(
                    tx,
                    self.clock.as_ref(),
                    &object,
                    DeletionReason::UploadRejected,
                )
                .await?;
                Ok::<(), AvatarError>(())
            })
            .await;
        if let Err(error) = released {
            tracing::error!(
                kind = error.kind(),
                "a fetched profile picture could not be released"
            );
        }
    }
}

const fn retryable(failure: FetchFailure) -> bool {
    matches!(
        failure,
        FetchFailure::Unreachable | FetchFailure::Timeout | FetchFailure::Status(500..=599)
    )
}

pub fn register_jobs(registry: Registry, service: AvatarService) -> Registry {
    registry.register(
        JobKind::AvatarFetchExternal,
        Idempotency::key("avatar.fetch_external replaces the avatar only with a new picture"),
        move |job: ClaimedJob| {
            let service = service.clone();
            async move { service.import(&job).await }
        },
    )
}

#[cfg(test)]
mod tests {
    use crate::features::identity_providers::http_client::{FetchFailure, ProviderHttpClient};

    #[tokio::test]
    async fn unit_avatar_fetch_refuses_private_and_plain_http_addresses() {
        let client = ProviderHttpClient::new();
        for blocked in [
            "https://127.0.0.1/a.png",
            "https://10.0.0.5/a.png",
            "https://169.254.169.254/latest/meta-data",
            "https://[::1]/a.png",
        ] {
            assert_eq!(
                client.public_document(blocked).await,
                Err(FetchFailure::Blocked),
                "{blocked}"
            );
        }
        for invalid in [
            "http://localhost/a.png",
            "http://cdn.example/a.png",
            "ftp://x/a",
        ] {
            assert_eq!(
                client.public_document(invalid).await,
                Err(FetchFailure::InvalidUrl),
                "{invalid}"
            );
        }
    }
}
