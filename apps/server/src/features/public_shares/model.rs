use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::domain::time::Timestamp;
use crate::features::users::model::UserId;
use crate::infra::http::json::{JsonField, JsonKind, JsonRequest};

/// Longest password `authorize` accepts, in bytes; a share password can
/// never be longer.
pub const MAX_PASSWORD_BYTES: usize = 256;
/// Children of one folder returned by a listing, per kind.
pub const MAX_LISTED_CHILDREN: i64 = 5000;
pub const GRANT_COOKIE_PREFIX: &str = "palmyra_share_";
/// Ids one archive request may name, files and folders together.
pub const MAX_ARCHIVE_IDS: usize = 1000;

/// A share row as the anonymous surface needs it. Never serialized.
#[derive(Debug, Clone)]
pub struct ShareRow {
    pub id: String,
    pub owner: UserId,
    pub public_id: String,
    pub alias: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub password_hash: Option<String>,
    pub expires_at: Option<Timestamp>,
    pub max_views: Option<i64>,
    pub max_downloads: Option<i64>,
    pub view_count: i64,
    pub download_count: i64,
    pub is_active: bool,
    pub suspended: bool,
    pub show_owner: bool,
    pub notify_downloads: bool,
    pub owner_active: bool,
    pub owner_name: String,
    pub item_count: i64,
    pub created_at: Timestamp,
}

impl ShareRow {
    /// Reachable at all: active, not suspended, not expired, owner active.
    /// Limits are decided separately because existing grants outlive them.
    pub fn open(&self, now: Timestamp) -> bool {
        self.owner_active
            && self.is_active
            && !self.suspended
            && self.expires_at.is_none_or(|at| at > now)
    }

    pub fn exhausted(&self) -> bool {
        let reached = |max: Option<i64>, count: i64| max.is_some_and(|max| count >= max);
        reached(self.max_views, self.view_count) || reached(self.max_downloads, self.download_count)
    }

    pub fn cookie_name(&self) -> String {
        format!("{GRANT_COOKIE_PREFIX}{}", self.public_id)
    }
}

/// One folder on the way from a file or folder up to the owner's root,
/// nearest first.
#[derive(Debug, Clone)]
pub struct ChainLink {
    pub id: String,
    pub name: String,
    pub deleting: bool,
    pub shared: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicShare {
    /// The link segment: `/s/{alias}`.
    pub alias: String,
    #[schema(required = true)]
    pub name: Option<String>,
    #[schema(required = true)]
    pub description: Option<String>,
    /// The owner's display name, only when the owner chose to show it.
    #[schema(required = true)]
    pub owner_name: Option<String>,
    /// The share has a password; `authorize` needs it.
    pub password_required: bool,
    /// The request carries a valid grant cookie for this share.
    pub granted: bool,
    #[schema(required = true)]
    pub expires_at: Option<String>,
    /// When the share was created.
    pub created_at: String,
    /// Root items that can currently be listed.
    #[schema(minimum = 0)]
    pub item_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicShareFolder {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum PublicShareEntryKind {
    File,
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicShareEntry {
    pub kind: PublicShareEntryKind,
    pub id: String,
    pub name: String,
    /// File size; for a folder, the total size of the files below it at
    /// any depth.
    #[schema(required = true, minimum = 0)]
    pub size_bytes: Option<i64>,
    /// The stored type of a file; `null` for a folder.
    #[schema(required = true)]
    pub mime_type: Option<String>,
    /// The owner's description of the file or folder.
    #[schema(required = true)]
    pub description: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicShareListing {
    /// The listed folder; `null` for the share's root items.
    #[schema(required = true)]
    pub folder: Option<PublicShareFolder>,
    /// From the shared folder down to the listed folder, both included;
    /// empty for the root items. Never reaches above the share.
    pub path: Vec<PublicShareFolder>,
    /// Root items in the order they were added; in a folder, subfolders
    /// first, then files, each by name.
    pub items: Vec<PublicShareEntry>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AuthorizeShareRequest {
    /// Required for a password-protected share; ignored otherwise.
    #[schema(nullable = true, max_length = 256)]
    pub password: Option<String>,
}

impl JsonRequest for AuthorizeShareRequest {
    const FIELDS: &'static [JsonField] = &[JsonField::optional("password", JsonKind::String)];
}

/// What an archive request names; both empty means the whole share.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArchiveSelection {
    pub files: Vec<String>,
    pub folders: Vec<String>,
}

impl ArchiveSelection {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.folders.is_empty()
    }
}

/// Canonical alias, or `None` when the text cannot be an alias at all.
pub fn normalize_alias(text: &str) -> Option<String> {
    let alias = text.to_ascii_lowercase();
    let shaped = (3..=64).contains(&alias.len())
        && alias.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
        });
    shaped.then_some(alias)
}

#[cfg(test)]
mod tests {
    use super::normalize_alias;

    #[test]
    fn unit_public_alias_is_lowercased_and_shape_checked() {
        assert_eq!(
            normalize_alias("Summer-Photos").as_deref(),
            Some("summer-photos")
        );
        assert_eq!(normalize_alias("ab"), None);
        assert_eq!(normalize_alias(&"a".repeat(65)), None);
        assert_eq!(normalize_alias("a/b/c"), None);
        assert_eq!(normalize_alias("ab%2e"), None);
    }
}
