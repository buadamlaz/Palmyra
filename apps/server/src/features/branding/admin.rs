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
    Actor, AuditAction, AuditEvent, ClientMetadata, Outcome, Target, TargetType,
};
use crate::features::audit::service::AuditService;
use crate::features::auth::sessions::AuthenticatedPrincipal;
use crate::features::settings::model::{AppSettings, AssetMode, BrandingSettings};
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
pub const COVER_VERSION_KEY: &str = "cover_version";

const RELEASE_TRANSACTION: &str = "branding.image.release";

// Every row of the picture's kinds is removed, current or not: a row left behind
// would pin its storage object, which the reaper could then never delete.
const RETIRE_LOGO_ROWS: &str = "DELETE FROM branding_assets
                                 WHERE kind IN ('logo', 'favicon')
                             RETURNING storage_object_id";

const RETIRE_COVER_ROWS: &str = "DELETE FROM branding_assets
                                  WHERE kind = 'og_default_image'
                              RETURNING storage_object_id";

const INSERT_OBJECT: &str = "INSERT INTO storage_objects (id, object_key, provider, size_bytes,
                                 checksum, checksum_algo, state, refcount, created_at, updated_at,
                                 finalized_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, 'sha256', 'active', 1, ?6, ?6, ?6)";

const INSERT_ASSET: &str = "INSERT INTO branding_assets (id, kind, storage_object_id, mime_type,
                                 size_bytes, width, height, is_current, created_at, created_by)
                            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?9)";

/// A picture administrators upload and reset as one thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picture {
    /// One image, stored as the logo and as the favicon.
    Logo,
    /// The link-card cover.
    Cover,
}

impl Picture {
    const fn kinds(self) -> &'static [BrandingKind] {
        match self {
            Self::Logo => &[BrandingKind::Logo, BrandingKind::Favicon],
            Self::Cover => &[BrandingKind::Cover],
        }
    }

    const fn main_kind(self) -> BrandingKind {
        match self {
            Self::Logo => BrandingKind::Logo,
            Self::Cover => BrandingKind::Cover,
        }
    }

    const fn replace_transaction(self) -> &'static str {
        match self {
            Self::Logo => "branding.logo.replace",
            Self::Cover => "branding.cover.replace",
        }
    }

    const fn reset_transaction(self) -> &'static str {
        match self {
            Self::Logo => "branding.logo.reset",
            Self::Cover => "branding.cover.reset",
        }
    }

    const fn retire_rows(self) -> &'static str {
        match self {
            Self::Logo => RETIRE_LOGO_ROWS,
            Self::Cover => RETIRE_COVER_ROWS,
        }
    }

    const fn version_key(self) -> &'static str {
        match self {
            Self::Logo => LOGO_VERSION_KEY,
            Self::Cover => COVER_VERSION_KEY,
        }
    }

    /// The modes switched along with the version; the cover has none.
    const fn mode_keys(self) -> &'static [&'static str] {
        match self {
            Self::Logo => &[LOGO_MODE_KEY, FAVICON_MODE_KEY],
            Self::Cover => &[],
        }
    }

    fn is_default(self, branding: &BrandingSettings) -> bool {
        match self {
            Self::Logo => {
                branding.logo_mode == AssetMode::Default
                    && branding.favicon_mode == AssetMode::Default
                    && branding.logo_version.is_none()
            }
            Self::Cover => branding.cover_version.is_none(),
        }
    }
}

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

/// The instance logo, favicon and link-card cover as administrators manage them. An uploaded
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
    /// `custom` while an uploaded cover is active, `default` for the bundled
    /// one. Link cards always show one of the two.
    pub cover_mode: BrandingAssetMode,
    /// The public cover URL, with `?v=` while an uploaded cover is active.
    #[schema(example = "/api/v1/public/branding/cover?v=3f2a9c0d1e4b5a6f")]
    pub cover_url: String,
}

impl From<&AppSettings> for AdminBranding {
    fn from(settings: &AppSettings) -> Self {
        let branding = &settings.branding;
        Self {
            logo_mode: branding.logo_mode.into(),
            favicon_mode: branding.favicon_mode.into(),
            logo_url: public_url(branding, BrandingAsset::Logo),
            favicon_url: public_url(branding, BrandingAsset::Favicon),
            cover_mode: branding.cover_mode().into(),
            cover_url: public_url(branding, BrandingAsset::Cover)
                .unwrap_or_else(|| BrandingAsset::Cover.public_path().to_owned()),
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
pub struct ImageUpload {
    pub info: ImageInfo,
    pub bytes: Bytes,
}

struct PlacedImage {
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

    /// Stores the image under each namespace of the picture (the logo is stored
    /// as the logo and as the favicon), then in one transaction makes it
    /// current, retires and tombstones the previous objects, switches the modes
    /// to `custom` with a new version and records the change.
    pub async fn replace(
        &self,
        picture: Picture,
        upload: &ImageUpload,
        admin: &AuthenticatedPrincipal,
        client: &ClientMetadata,
    ) -> Result<AdminBranding, BrandingAdminError> {
        let size =
            u64::try_from(upload.bytes.len()).map_err(|_| BrandingAdminError::SizeOutOfRange)?;
        let mut placed = Vec::with_capacity(picture.kinds().len());
        for &kind in picture.kinds() {
            let image = PlacedImage {
                kind,
                id: StorageObjectId::generate(self.clock.as_ref()),
                key: ObjectKey::allocate(KeyNamespace::Branding(kind)),
            };
            let body: ObjectBody = Box::pin(std::io::Cursor::new(upload.bytes.clone()));
            let hint = PutHint {
                declared_len: Some(size),
                content_type: Some(upload.info.kind.mime().to_owned()),
            };
            let stored = self.storage.put_stream(&image.key, body, hint).await;
            placed.push(image);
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
            .update_group(picture.replace_transaction(), async |tx| {
                self.replace_in_tx(tx, picture, upload, size, &placed, &acting)
                    .await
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
        picture: Picture,
        upload: &ImageUpload,
        size: u64,
        placed: &[PlacedImage],
        acting: &Acting<'_>,
    ) -> Result<(), BrandingAdminError> {
        let provider = self.storage.describe().provider;
        let size_column = i64::try_from(size).map_err(|_| BrandingAdminError::SizeOutOfRange)?;
        let checksum = sha256_hex(&upload.bytes);
        let version = &checksum.as_str()[..LOGO_VERSION_CHARS];
        let now = acting.at.to_string();
        let retired = retire_rows(tx, picture).await?;
        let mut main_asset = None;
        for image in placed {
            sqlx::query(INSERT_OBJECT)
                .bind(image.id.to_string())
                .bind(image.key.as_str())
                .bind(provider.as_str())
                .bind(size_column)
                .bind(checksum.as_str())
                .bind(&now)
                .execute(tx.executor())
                .await?;
            let asset = BrandingAssetId::generate(self.clock.as_ref()).to_string();
            sqlx::query(INSERT_ASSET)
                .bind(&asset)
                .bind(image.kind.as_str())
                .bind(image.id.to_string())
                .bind(upload.info.kind.mime())
                .bind(size_column)
                .bind(i64::from(upload.info.width))
                .bind(i64::from(upload.info.height))
                .bind(&now)
                .bind(acting.admin_id)
                .execute(tx.executor())
                .await?;
            if image.kind == picture.main_kind() {
                main_asset = Some(asset);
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
        for key in picture.mode_keys() {
            self.write(tx, key, custom, acting).await?;
        }
        self.write(
            tx,
            picture.version_key(),
            SettingValueInput::String(version),
            acting,
        )
        .await?;
        let spec = actions::branding_image_changed(
            match picture {
                Picture::Logo => AuditAction::BrandingLogoChanged,
                Picture::Cover => AuditAction::BrandingCoverChanged,
            },
            upload.info.kind.mime(),
            upload.info.width,
            upload.info.height,
            size,
            version,
        );
        let mut target = Target::new(TargetType::BrandingAsset).label(picture.main_kind().as_str());
        if let Some(asset) = &main_asset {
            target = target.id(asset);
        }
        self.record(tx, spec, target, acting).await
    }

    /// Returns the picture to the bundled default: the modes become `default`,
    /// the version is cleared, every row of the picture is retired and its
    /// object tombstoned, and the reset is recorded. Nothing is written or
    /// audited when the default is already in effect.
    pub async fn reset(
        &self,
        picture: Picture,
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
            .update_group(picture.reset_transaction(), async |tx| {
                self.reset_in_tx(tx, picture, &acting).await
            })
            .await?;
        Ok(self.current())
    }

    async fn reset_in_tx(
        &self,
        tx: &mut WriteTx<'_>,
        picture: Picture,
        acting: &Acting<'_>,
    ) -> Result<(), BrandingAdminError> {
        let rows = settings_repo::load_all_in_tx(tx).await?;
        let current = snapshot::build(&rows, &self.settings.keys())?;
        let retired = retire_rows(tx, picture).await?;
        if retired.is_empty() && picture.is_default(&current.branding) {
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
        for key in picture.mode_keys() {
            self.write(tx, key, default, acting).await?;
        }
        self.write(tx, picture.version_key(), SettingValueInput::Null, acting)
            .await?;
        let retired_objects = u64::try_from(retired.len()).unwrap_or(u64::MAX);
        let spec = actions::branding_image_reset(
            match picture {
                Picture::Logo => AuditAction::BrandingLogoReset,
                Picture::Cover => AuditAction::BrandingCoverReset,
            },
            retired_objects,
        );
        let target = Target::new(TargetType::BrandingAsset).label(picture.main_kind().as_str());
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
    async fn release(&self, placed: &[PlacedImage], size: Option<u64>) {
        let provider = self.storage.describe().provider;
        let released = self
            .pools
            .write_tx(self.clock.as_ref(), RELEASE_TRANSACTION, async |tx| {
                for image in placed {
                    let object = PlacedObject {
                        id: image.id,
                        key: &image.key,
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

async fn retire_rows(
    tx: &mut WriteTx<'_>,
    picture: Picture,
) -> Result<Vec<StorageObjectId>, BrandingAdminError> {
    let ids: Vec<(String,)> = sqlx::query_as(picture.retire_rows())
        .fetch_all(tx.executor())
        .await?;
    ids.into_iter()
        .map(|(id,)| {
            id.parse()
                .map_err(|_| LifecycleError::CorruptRow("storage_object_id").into())
        })
        .collect()
}
