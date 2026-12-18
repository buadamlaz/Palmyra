use std::borrow::Cow;
use std::sync::Arc;

use axum::body::Bytes;
use http::{HeaderMap, HeaderValue};
use rust_embed::RustEmbed;

use tokio::io::AsyncReadExt;

use super::image::MAX_IMAGE_BYTES;
use super::manifest::WebAppManifest;
use super::model::{AssetResolution, BrandingAsset, BundledAsset, ManifestSettings};
use super::repo::{self, CurrentAsset};
use crate::features::settings::model::{AssetMode, BrandingSettings};
use crate::infra::db::{DbError, ReadPool};
use crate::infra::http::etag::{matches_validator, weak_etag, weak_etag_from_sha256};
use crate::storage::error::StorageError;
use crate::storage::key::ObjectKey;
use crate::storage::provider::{ObjectBody, StorageProvider};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedManifest {
    body: Bytes,
    etag: HeaderValue,
}

impl RenderedManifest {
    pub fn body(&self) -> &Bytes {
        &self.body
    }

    pub const fn etag(&self) -> &HeaderValue {
        &self.etag
    }
}

pub fn render_manifest(settings: &ManifestSettings<'_>) -> serde_json::Result<RenderedManifest> {
    let body = serde_json::to_vec(&WebAppManifest::new(settings))?;
    let etag = weak_etag(&body);
    Ok(RenderedManifest {
        body: Bytes::from(body),
        etag,
    })
}

pub const fn resolve(branding: &BrandingSettings, asset: BrandingAsset) -> AssetResolution {
    match asset {
        BrandingAsset::Logo => main(branding.logo_mode, asset, BundledAsset::Logo),
        BrandingAsset::Favicon => main(branding.favicon_mode, asset, BundledAsset::Favicon),
        // Link cards always have a picture: the uploaded cover or the bundled one.
        BrandingAsset::Cover => main(branding.cover_mode(), asset, BundledAsset::Cover),
    }
}

const fn main(mode: AssetMode, asset: BrandingAsset, bundled: BundledAsset) -> AssetResolution {
    match mode {
        AssetMode::Default => AssetResolution::Bundled(bundled),
        AssetMode::Custom => AssetResolution::Custom(asset),
        AssetMode::Disabled => AssetResolution::Disabled,
    }
}

/// The URL the SPA, the favicon link and the admin settings use for an asset.
/// While the asset resolves to an uploaded image it carries `?v=` with the
/// image's version, so a replaced image gets a URL that no cache has seen.
pub fn public_url(branding: &BrandingSettings, asset: BrandingAsset) -> Option<String> {
    let resolution = resolve(branding, asset);
    if !resolution.is_served() {
        return None;
    }
    let path = asset.public_path();
    let version = match resolution {
        AssetResolution::Custom(BrandingAsset::Logo | BrandingAsset::Favicon) => {
            branding.logo_version.as_deref()
        }
        AssetResolution::Custom(BrandingAsset::Cover) => branding.cover_version.as_deref(),
        AssetResolution::Bundled(_) | AssetResolution::Disabled => None,
    };
    Some(match version {
        Some(version) => format!("{path}?v={version}"),
        None => path.to_owned(),
    })
}

#[derive(RustEmbed)]
#[folder = "../web/public/branding"]
struct Defaults;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundledBytes {
    pub bytes: Bytes,
    pub etag: HeaderValue,
    pub content_type: HeaderValue,
}

impl BundledAsset {
    const fn file_name(self) -> &'static str {
        match self {
            Self::Logo => "logo.png",
            Self::Favicon => "favicon.png",
            Self::Cover => "cover.jpg",
        }
    }

    const fn content_type(self) -> HeaderValue {
        match self {
            Self::Logo | Self::Favicon => HeaderValue::from_static("image/png"),
            Self::Cover => HeaderValue::from_static("image/jpeg"),
        }
    }

    pub fn load(self) -> Option<BundledBytes> {
        Defaults::get(self.file_name()).map(|file| BundledBytes {
            bytes: match file.data {
                Cow::Borrowed(bytes) => Bytes::from_static(bytes),
                Cow::Owned(bytes) => Bytes::from(bytes),
            },
            etag: weak_etag_from_sha256(file.metadata.sha256_hash()),
            content_type: self.content_type(),
        })
    }
}

#[derive(Debug)]
pub enum CustomAssetError {
    Missing,
    Db(DbError),
    Storage(StorageError),
}

pub enum CustomBody {
    NotModified,
    Stream { size_bytes: u64, body: ObjectBody },
}

pub struct CustomBytes {
    pub etag: HeaderValue,
    pub content_type: HeaderValue,
    pub body: CustomBody,
}

#[derive(Clone)]
pub struct BrandingService {
    reader: ReadPool,
    storage: Arc<dyn StorageProvider>,
}

impl BrandingService {
    pub fn new(reader: ReadPool, storage: Arc<dyn StorageProvider>) -> Self {
        Self { reader, storage }
    }

    /// Reads an uploaded asset whole, for a mail that carries it inline.
    /// `None` while nothing is uploaded or the object is over the upload cap.
    pub async fn read_custom(
        &self,
        asset: BrandingAsset,
    ) -> Result<Option<(String, Vec<u8>)>, CustomAssetError> {
        let Some(CurrentAsset {
            mime_type,
            object_key,
            ..
        }) = repo::current(&self.reader, asset)
            .await
            .map_err(CustomAssetError::Db)?
        else {
            return Ok(None);
        };
        let key = ObjectKey::parse(&object_key)
            .map_err(|_| CustomAssetError::Storage(StorageError::InvalidKey))?;
        let (stat, body) = self
            .storage
            .open_read(&key)
            .await
            .map_err(CustomAssetError::Storage)?;
        let cap = u64::try_from(MAX_IMAGE_BYTES).unwrap_or(u64::MAX);
        if stat.size > cap {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        let read = body.take(cap).read_to_end(&mut bytes).await;
        read.map_err(|error| CustomAssetError::Storage(StorageError::from(error)))?;
        Ok(Some((mime_type, bytes)))
    }

    pub async fn open_custom(
        &self,
        asset: BrandingAsset,
        request_headers: &HeaderMap,
    ) -> Result<CustomBytes, CustomAssetError> {
        let CurrentAsset {
            mime_type,
            storage_object_id,
            object_key,
        } = repo::current(&self.reader, asset)
            .await
            .map_err(CustomAssetError::Db)?
            .ok_or(CustomAssetError::Missing)?;
        let etag = weak_etag(storage_object_id.as_bytes());
        let content_type =
            HeaderValue::try_from(mime_type).map_err(|_| CustomAssetError::Missing)?;
        if matches_validator(request_headers, &etag) {
            return Ok(CustomBytes {
                etag,
                content_type,
                body: CustomBody::NotModified,
            });
        }
        let key = ObjectKey::parse(&object_key)
            .map_err(|_| CustomAssetError::Storage(StorageError::InvalidKey))?;
        let (stat, body) = self
            .storage
            .open_read(&key)
            .await
            .map_err(CustomAssetError::Storage)?;
        Ok(CustomBytes {
            etag,
            content_type,
            body: CustomBody::Stream {
                size_bytes: stat.size,
                body,
            },
        })
    }
}
