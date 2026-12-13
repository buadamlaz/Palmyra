use std::fmt;
use std::sync::Arc;

use axum::body::Bytes;
use serde::Serialize;
use utoipa::ToSchema;

use super::image::ImageInfo;
use super::model::BrandingAsset;
use super::service::public_url;
use crate::domain::clock::Clock;
use crate::domain::id::Id;
use crate::domain::time::{InvalidTimestamp, Timestamp};
use crate::features::audit::actions;
use crate::features::audit::error::AuditError;
use crate::features::audit::model::{
    Actor, AuditEvent, ClientMetadata, Outcome, Target, TargetType,
};
use crate::features::audit::service::AuditService;
use crate::features::auth::sessions::AuthenticatedPrincipal;
use crate::features::settings::model::{AppSettings, AssetMode};
use crate::features::settings::service::SettingValueInput;
use crate::features::settings::{repo as settings_repo, snapshot};
use crate::features::settings::{SettingsError, SettingsService};
use crate::infra::crypto::hash::sha256_hex;
use crate::infra::db::{DbError, DbPools, WriteTx};
use crate::infra::http::error::ApiError;
use crate::storage::error::StorageError;
use crate::storage::key::{BrandingKind, KeyNamespace, ObjectKey};
use crate::storage::lifecycle::{
    tombstone, tombstone_uncommitted, DeletionReason, LifecycleError, PlacedObject, StorageObjectId,
};
use crate::storage::provider::{ObjectBody, PutHint, StorageProvider};

pub const LOGO_VERSION_CHARS: usize = 16;
pub const LOGO_MODE_KEY: &str = "logo_mode";
pub const FAVICON_MODE_KEY: &str = "favicon_mode";
pub const LOGO_VERSION_KEY: &str = "logo_version";

const REPLACE_TRANSACTION: &str = "branding.logo.replace";
const RESET_TRANSACTION: &str = "branding.logo.reset";
const RELEASE_TRANSACTION: &str = "branding.logo.release";
const LOGO_KINDS: [BrandingKind; 2] = [BrandingKind::Logo, BrandingKind::Favicon];

// Every row of the logo kinds is removed, current or not: a row left behind
// would pin its storage object, which the reaper could then never delete.
const RETIRE_LOGO_ROWS: &str = "DELETE FROM branding_assets
                                 WHERE kind IN ('logo', 'favicon')
                             RETURNING storage_object_id";

const INSERT_OBJECT: &str = "INSERT INTO storage_objects (id, object_key, provider, size_bytes,
                                 checksum, checksum_algo, state, refcount, created_at, updated_at,
                                 finalized_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, 'sha256', 'active', 1, ?6, ?6, ?6)";

const INSERT_ASSET: &str = "INSERT INTO branding_assets (id, kind, storage_object_id, mime_type,
                                 size_bytes, width, height, is_current, created_at, created_by)
                            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?9)";

pub enum BrandingAssetRow {}

pub type BrandingAssetId = Id<BrandingAssetRow>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum BrandingAssetMode {
    Default,
    Custom,
    Disabled,
}

impl From<AssetMode> for BrandingAssetMode {
    fn from(mode: AssetMode) -> Self {
        match mode {
            AssetMode::Default => Self::Default,
            AssetMode::Custom => Self::Custom,
            AssetMode::Disabled => Self::Disabled,
        }
    }
}

/// The instance logo and favicon as administrators manage them. An uploaded
/// logo is also the favicon, so both switch to `custom` together and back to
/// `default` together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminBranding {
    /// `custom` while an uploaded logo is active, `default` for the bundled logo.
    pub logo_mode: BrandingAssetMode,
    /// Follows `logoMode` after an upload or a reset.
    pub favicon_mode: BrandingAssetMode,
    /// The public logo URL. While a custom logo is active it carries `?v=` with
    /// a digest prefix of the image, so it changes whenever the logo does.
    /// `null` when the logo is disabled.
    #[schema(
        required = true,
        example = "/api/v1/public/branding/logo?v=3f2a9c0d1e4b5a6f"
    )]
    pub logo_url: Option<String>,
    /// The public favicon URL, versioned like `logoUrl`.
    #[schema(
        required = true,
        example = "/api/v1/public/branding/favicon?v=3f2a9c0d1e4b5a6f"
    )]
    pub favicon_url: Option<String>,
}

impl From<&AppSettings> for AdminBranding {
    fn from(settings: &AppSettings) -> Self {
        let branding = &settings.branding;
        Self {
            logo_mode: branding.logo_mode.into(),
            favicon_mode: branding.favicon_mode.into(),
            logo_url: public_url(branding, BrandingAsset::Logo),
            favicon_url: public_url(branding, BrandingAsset::Favicon),
        }
    }
}

#[derive(Debug)]
pub enum BrandingAdminError {
    Settings(SettingsError),
    Audit(AuditError),
    Db(DbError),
    Time(InvalidTimestamp),
    Lifecycle(LifecycleError),
    Storage(StorageError),
    SizeOutOfRange,
}

impl BrandingAdminError {
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Settings(error) => error.kind(),
            Self::Audit(error) => error.kind(),
            Self::Db(error) => error.kind().as_str(),
            Self::Time(_) => "branding_time_out_of_range",
            Self::Lifecycle(error) => error.kind(),
            Self::Storage(_) => "branding_storage_failed",
            Self::SizeOutOfRange => "branding_size_out_of_range",
        }
    }

    pub fn into_api_error(self) -> ApiError {
        match self {
            Self::Db(error)
            | Self::Settings(SettingsError::Db(error))
            | Self::Audit(AuditError::Db(error))
            | Self::Lifecycle(LifecycleError::Db(error)) => ApiError::new(error.api_code()),
            Self::Storage(error) => ApiError::from(error),
            Self::Settings(_)
            | Self::Audit(_)
            | Self::Time(_)
            | Self::Lifecycle(_)
            | Self::SizeOutOfRange => ApiError::internal(),
        }
    }
}

impl fmt::Display for BrandingAdminError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Settings(error) => write!(f, "branding settings operation failed: {error}"),
            Self::Audit(error) => write!(f, "branding audit failed: {error}"),
            Self::Db(error) => write!(f, "branding database operation failed: {error}"),
            Self::Time(error) => write!(
                f,
                "the server clock is outside the supported range: {error}"
            ),
            Self::Lifecycle(error) => write!(f, "branding object lifecycle failed: {error}"),
            Self::Storage(error) => write!(f, "branding object could not be stored: {error}"),
            Self::SizeOutOfRange => f.write_str("the image size exceeds the database range"),
        }
    }
}

impl std::error::Error for BrandingAdminError {}

impl From<SettingsError> for BrandingAdminError {
    fn from(error: SettingsError) -> Self {
        Self::Settings(error)
    }
}

impl From<AuditError> for BrandingAdminError {
    fn from(error: AuditError) -> Self {
        Self::Audit(error)
    }
}

impl From<DbError> for BrandingAdminError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for BrandingAdminError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::from(error))
    }
}

impl From<InvalidTimestamp> for BrandingAdminError {
    fn from(error: InvalidTimestamp) -> Self {
        Self::Time(error)
    }
}

impl From<LifecycleError> for BrandingAdminError {
    fn from(error: LifecycleError) -> Self {
        Self::Lifecycle(error)
    }
}

impl From<StorageError> for BrandingAdminError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error)
    }
}

/// An accepted image: the inspected header and the bytes it came from.
pub struct LogoUpload {
    pub info: ImageInfo,
    pub bytes: Bytes,
}

struct PlacedLogo {
    kind: BrandingKind,
    id: StorageObjectId,
    key: ObjectKey,
}

struct Acting<'a> {
    actor: Actor,
    admin_id: &'a str,
    client: &'a ClientMetadata,
    at: Timestamp,
}

#[derive(Clone)]
pub struct BrandingAdminService {
    pools: DbPools,
    clock: Arc<dyn Clock>,
    storage: Arc<dyn StorageProvider>,
    settings: SettingsService,
    audit: AuditService,
}

impl fmt::Debug for BrandingAdminService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BrandingAdminService")
            .finish_non_exhaustive()
    }
}

impl BrandingAdminService {
    pub fn new(
        pools: DbPools,
        clock: Arc<dyn Clock>,
        storage: Arc<dyn StorageProvider>,
        settings: SettingsService,
        audit: AuditService,
    ) -> Self {
        Self {
            pools,
            clock,
            storage,
            settings,
            audit,
        }
    }

    pub fn current(&self) -> AdminBranding {
        AdminBranding::from(self.settings.current().as_ref())
    }

    /// Stores the image twice, once under each of the logo and favicon
    /// namespaces, then in one transaction makes both current, retires and
    /// tombstones the previous logo and favicon objects, switches both modes to
    /// `custom` with a new version and records `BRANDING_LOGO_CHANGED`.
    pub async fn replace_logo(
        &self,
        upload: &LogoUpload,
        admin: &AuthenticatedPrincipal,
        client: &ClientMetadata,
    ) -> Result<AdminBranding, BrandingAdminError> {
        let size =
            u64::try_from(upload.bytes.len()).map_err(|_| BrandingAdminError::SizeOutOfRange)?;
        let mut placed = Vec::with_capacity(LOGO_KINDS.len());
        for kind in LOGO_KINDS {
            let logo = PlacedLogo {
                kind,
                id: StorageObjectId::generate(self.clock.as_ref()),
                key: ObjectKey::allocate(KeyNamespace::Branding(kind)),
            };
            let body: ObjectBody = Box::pin(std::io::Cursor::new(upload.bytes.clone()));
            let hint = PutHint {
                declared_len: Some(size),
                content_type: Some(upload.info.kind.mime().to_owned()),
            };
            let stored = self.storage.put_stream(&logo.key, body, hint).await;
            placed.push(logo);
            if let Err(error) = stored {
                self.release(&placed, None).await;
                return Err(error.into());
            }
        }

        let admin_id = admin.user_id.to_string();
        let acting = Acting {
            actor: Actor::user(&admin_id, &admin.username),
            admin_id: &admin_id,
            client,
            at: Timestamp::try_from(self.clock.now())?,
        };
        let committed = self
            .settings
            .update_group(REPLACE_TRANSACTION, async |tx| {
                self.replace_in_tx(tx, upload, size, &placed, &acting).await
            })
            .await;
        if committed.is_err() {
            self.release(&placed, Some(size)).await;
        }
        committed.map(|()| self.current())
    }

    async fn replace_in_tx(
        &self,
        tx: &mut WriteTx<'_>,
        upload: &LogoUpload,
        size: u64,
        placed: &[PlacedLogo],
        acting: &Acting<'_>,
    ) -> Result<(), BrandingAdminError> {
        let provider = self.storage.describe().provider;
        let size_column = i64::try_from(size).map_err(|_| BrandingAdminError::SizeOutOfRange)?;
        let checksum = sha256_hex(&upload.bytes);
        let version = &checksum.as_str()[..LOGO_VERSION_CHARS];
        let now = acting.at.to_string();
        let retired = retire_logo_rows(tx).await?;
        let mut logo_asset = None;
        for logo in placed {
            sqlx::query(INSERT_OBJECT)
                .bind(logo.id.to_string())
                .bind(logo.key.as_str())
                .bind(provider.as_str())
                .bind(size_column)
                .bind(checksum.as_str())
                .bind(&now)
                .execute(tx.executor())
                .await?;
            let asset = BrandingAssetId::generate(self.clock.as_ref()).to_string();
            sqlx::query(INSERT_ASSET)
                .bind(&asset)
                .bind(logo.kind.as_str())
                .bind(logo.id.to_string())
                .bind(upload.info.kind.mime())
                .bind(size_column)
                .bind(i64::from(upload.info.width))
                .bind(i64::from(upload.info.height))
                .bind(&now)
                .bind(acting.admin_id)
                .execute(tx.executor())
                .await?;
            if logo.kind == BrandingKind::Logo {
                logo_asset = Some(asset);
            }
        }
        tombstone(
            tx,
            self.clock.as_ref(),
            &retired,
            DeletionReason::BrandingReplaced,
        )
        .await?;
        let custom = SettingValueInput::String(AssetMode::Custom.as_str());
        self.write(tx, LOGO_MODE_KEY, custom, acting).await?;
        self.write(tx, FAVICON_MODE_KEY, custom, acting).await?;
        self.write(
            tx,
            LOGO_VERSION_KEY,
            SettingValueInput::String(version),
            acting,
        )
        .await?;
        let spec = actions::branding_logo_changed(
            upload.info.kind.mime(),
            upload.info.width,
            upload.info.height,
            size,
            version,
        );
        let mut target = Target::new(TargetType::BrandingAsset).label(BrandingKind::Logo.as_str());
        if let Some(asset) = &logo_asset {
            target = target.id(asset);
        }
        self.record(tx, spec, target, acting).await
    }

    /// Returns the logo and favicon to the bundled defaults: both modes become
    /// `default`, the version is cleared, every logo and favicon row is retired
    /// and its object tombstoned, and `BRANDING_LOGO_RESET` is recorded. Nothing
    /// is written or audited when the defaults are already in effect.
    pub async fn reset_logo(
        &self,
        admin: &AuthenticatedPrincipal,
        client: &ClientMetadata,
    ) -> Result<AdminBranding, BrandingAdminError> {
        let admin_id = admin.user_id.to_string();
        let acting = Acting {
            actor: Actor::user(&admin_id, &admin.username),
            admin_id: &admin_id,
            client,
            at: Timestamp::try_from(self.clock.now())?,
        };
        self.settings
            .update_group(RESET_TRANSACTION, async |tx| {
                self.reset_in_tx(tx, &acting).await
            })
            .await?;
        Ok(self.current())
    }

    async fn reset_in_tx(
        &self,
        tx: &mut WriteTx<'_>,
        acting: &Acting<'_>,
    ) -> Result<(), BrandingAdminError> {
        let rows = settings_repo::load_all_in_tx(tx).await?;
        let current = snapshot::build(&rows, &self.settings.keys())?;
        let branding = &current.branding;
        let retired = retire_logo_rows(tx).await?;
        let already_default = retired.is_empty()
            && branding.logo_mode == AssetMode::Default
            && branding.favicon_mode == AssetMode::Default
            && branding.logo_version.is_none();
        if already_default {
            return Ok(());
        }
        tombstone(
            tx,
            self.clock.as_ref(),
            &retired,
            DeletionReason::BrandingReplaced,
        )
        .await?;
        let default = SettingValueInput::String(AssetMode::Default.as_str());
        self.write(tx, LOGO_MODE_KEY, default, acting).await?;
        self.write(tx, FAVICON_MODE_KEY, default, acting).await?;
        self.write(tx, LOGO_VERSION_KEY, SettingValueInput::Null, acting)
            .await?;
        let retired_objects = u64::try_from(retired.len()).unwrap_or(u64::MAX);
        let spec = actions::branding_logo_reset(retired_objects);
        let target = Target::new(TargetType::BrandingAsset).label(BrandingKind::Logo.as_str());
        self.record(tx, spec, target, acting).await
    }

    async fn write(
        &self,
        tx: &mut WriteTx<'_>,
        key: &str,
        value: SettingValueInput<'_>,
        acting: &Acting<'_>,
    ) -> Result<(), BrandingAdminError> {
        self.settings
            .write_setting(tx, key, value, Some(acting.admin_id))
            .await?;
        Ok(())
    }

    async fn record(
        &self,
        tx: &mut WriteTx<'_>,
        spec: actions::ActionSpec,
        target: Target,
        acting: &Acting<'_>,
    ) -> Result<(), BrandingAdminError> {
        let event = AuditEvent::new(spec, acting.actor.clone(), Outcome::Success, acting.at)
            .with_target(target)
            .with_client(acting.client.clone());
        self.audit.record_in_tx(tx, &event).await?;
        Ok(())
    }

    // Objects written before a failed commit are recorded as tombstoned and
    // queued for deletion, so no uploaded byte outlives the request.
    async fn release(&self, placed: &[PlacedLogo], size: Option<u64>) {
        let provider = self.storage.describe().provider;
        let released = self
            .pools
            .write_tx(self.clock.as_ref(), RELEASE_TRANSACTION, async |tx| {
                for logo in placed {
                    let object = PlacedObject {
                        id: logo.id,
                        key: &logo.key,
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
                }
                Ok::<(), BrandingAdminError>(())
            })
            .await;
        if let Err(error) = released {
            tracing::error!(
                kind = error.kind(),
                "an uploaded branding object could not be released"
            );
        }
    }
}

async fn retire_logo_rows(
    tx: &mut WriteTx<'_>,
) -> Result<Vec<StorageObjectId>, BrandingAdminError> {
    let ids: Vec<(String,)> = sqlx::query_as(RETIRE_LOGO_ROWS)
        .fetch_all(tx.executor())
        .await?;
    ids.into_iter()
        .map(|(id,)| {
            id.parse()
                .map_err(|_| LifecycleError::CorruptRow("storage_object_id").into())
        })
        .collect()
}
