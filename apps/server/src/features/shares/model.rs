use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

use crate::domain::alias::Alias;
use crate::domain::email::Email;
use crate::domain::id::Id;
use crate::domain::naming::is_forbidden_in_name;
use crate::domain::time::Timestamp;
use crate::features::email::link_mail::{parse_addresses, AddressRow, LinkMailState};
use crate::features::files::FileId;
use crate::features::folders::FolderId;
use crate::infra::http::json::{present, JsonField, JsonKind, JsonRequest};

use super::error::ShareError;

pub const MAX_NAME_CHARS: usize = 255;
pub const MAX_DESCRIPTION_CHARS: usize = 2000;
pub const MIN_PASSWORD_CHARS: usize = 8;
pub const MAX_PASSWORD_BYTES: usize = 256;
/// Root items (files plus folders) one share may reference.
pub const MAX_ITEMS: usize = 1000;
/// Ids accepted in one create or add-items request.
pub const MAX_ITEMS_PER_REQUEST: usize = 1000;
pub const MAX_LIMIT: u32 = 1_000_000_000;
pub const PUBLIC_ID_LEN: usize = 24;

pub enum Share {}
pub type ShareId = Id<Share>;

pub enum ShareItemTag {}
pub type ShareItemId = Id<ShareItemTag>;

pub enum ShareRecipientTag {}
pub type ShareRecipientId = Id<ShareRecipientTag>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ShareItemKind {
    File,
    Folder,
}

impl ShareItemKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Folder => "folder",
        }
    }
}

/// Lifecycle state seen by the owner. Anonymous visitors never see it: for
/// them anything but `active` is the same "not available" answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ShareState {
    Active,
    Inactive,
    Expired,
    Exhausted,
    Suspended,
}

impl ShareState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Inactive => "inactive",
            Self::Expired => "expired",
            Self::Exhausted => "exhausted",
            Self::Suspended => "suspended",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ShareRecord {
    pub id: ShareId,
    pub alias: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub password_protected: bool,
    pub expires_at: Option<Timestamp>,
    pub max_views: Option<i64>,
    pub max_downloads: Option<i64>,
    pub view_count: i64,
    pub download_count: i64,
    pub is_active: bool,
    pub suspended: bool,
    pub show_owner: bool,
    pub notify_downloads: bool,
    pub delete_on_expiry: bool,
    pub item_count: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub last_accessed_at: Option<Timestamp>,
}

impl ShareRecord {
    pub fn state(&self, now: Timestamp) -> ShareState {
        let reached = |max: Option<i64>, count: i64| max.is_some_and(|max| count >= max);
        if self.suspended {
            ShareState::Suspended
        } else if !self.is_active {
            ShareState::Inactive
        } else if self.expires_at.is_some_and(|at| at <= now) {
            ShareState::Expired
        } else if reached(self.max_views, self.view_count)
            || reached(self.max_downloads, self.download_count)
        {
            ShareState::Exhausted
        } else {
            ShareState::Active
        }
    }
}

/// The SQL twin of `ShareRecord::state(now) == ShareState::Active` over the
/// `shares` row aliased `$share`, with `$now` the canonical timestamp text.
/// Keep both in step: the overview counts shares with it, and its flow test
/// compares the count with the states `GET /api/v1/shares` reports.
macro_rules! share_active_sql {
    ($share:literal, $now:literal) => {
        concat!(
            "(",
            $share,
            ".suspended_at IS NULL AND ",
            $share,
            ".is_active = 1 AND (",
            $share,
            ".expires_at IS NULL OR ",
            $share,
            ".expires_at > ",
            $now,
            ") AND (",
            $share,
            ".max_views IS NULL OR ",
            $share,
            ".view_count < ",
            $share,
            ".max_views) AND (",
            $share,
            ".max_downloads IS NULL OR ",
            $share,
            ".download_count < ",
            $share,
            ".max_downloads))"
        )
    };
}

pub(crate) use share_active_sql;

#[derive(Debug, Clone)]
pub struct ShareItemRecord {
    pub id: ShareItemId,
    pub kind: ShareItemKind,
    pub target_id: String,
    pub name: String,
    pub size_bytes: i64,
    pub file_count: Option<i64>,
    pub content_type: Option<String>,
    pub added_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareSummary {
    pub id: String,
    /// The link segment: `/s/{alias}`.
    pub alias: String,
    #[schema(required = true)]
    pub name: Option<String>,
    #[schema(required = true)]
    pub description: Option<String>,
    pub state: ShareState,
    pub password_protected: bool,
    #[schema(required = true)]
    pub expires_at: Option<String>,
    #[schema(required = true, minimum = 1)]
    pub max_views: Option<i64>,
    #[schema(required = true, minimum = 1)]
    pub max_downloads: Option<i64>,
    #[schema(minimum = 0)]
    pub view_count: i64,
    #[schema(minimum = 0)]
    pub download_count: i64,
    pub is_active: bool,
    pub show_owner: bool,
    /// Mail the owner when files are downloaded through the link.
    pub notify_on_download: bool,
    /// Delete the shared files and folders from My Files once the share
    /// expires. Only set together with an expiry.
    pub delete_files_on_expiry: bool,
    /// Root items still referenced by the share.
    #[schema(minimum = 0)]
    pub item_count: i64,
    pub created_at: String,
    pub updated_at: String,
    #[schema(required = true)]
    pub last_accessed_at: Option<String>,
}

impl ShareSummary {
    pub fn new(record: ShareRecord, now: Timestamp) -> Self {
        let state = record.state(now);
        Self {
            id: record.id.to_string(),
            alias: record.alias,
            name: record.name,
            description: record.description,
            state,
            password_protected: record.password_protected,
            expires_at: record.expires_at.map(|at| at.to_string()),
            max_views: record.max_views,
            max_downloads: record.max_downloads,
            view_count: record.view_count,
            download_count: record.download_count,
            is_active: record.is_active,
            show_owner: record.show_owner,
            notify_on_download: record.notify_downloads,
            delete_files_on_expiry: record.delete_on_expiry,
            item_count: record.item_count,
            created_at: record.created_at.to_string(),
            updated_at: record.updated_at.to_string(),
            last_accessed_at: record.last_accessed_at.map(|at| at.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareItem {
    /// The share item id, used to remove the item from the share.
    pub id: String,
    pub kind: ShareItemKind,
    /// The id of the shared file or folder.
    pub target_id: String,
    pub name: String,
    /// The file's size, or for a folder the total size of the files in it
    /// and in its subfolders.
    #[schema(minimum = 0)]
    pub size_bytes: i64,
    /// For a folder, how many files it and its subfolders hold; `null` for a file.
    #[schema(required = true, minimum = 0)]
    pub file_count: Option<i64>,
    /// The file's stored media type, for its icon; `null` for a folder.
    #[schema(required = true)]
    pub content_type: Option<String>,
    pub added_at: String,
}

impl From<ShareItemRecord> for ShareItem {
    fn from(record: ShareItemRecord) -> Self {
        Self {
            id: record.id.to_string(),
            kind: record.kind,
            target_id: record.target_id,
            name: record.name,
            size_bytes: record.size_bytes,
            file_count: record.file_count,
            content_type: record.content_type,
            added_at: record.added_at.to_string(),
        }
    }
}

/// An address the owner sent the link to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareRecipientView {
    pub id: String,
    pub email: String,
    pub added_at: String,
    /// When the last mail was queued; `null` when none was.
    #[schema(required = true)]
    pub last_notified_at: Option<String>,
    #[schema(minimum = 0)]
    pub notify_count: i64,
    /// `null` when the address was added without a mail.
    #[schema(required = true)]
    pub last_notify_state: Option<LinkMailState>,
}

impl From<AddressRow> for ShareRecipientView {
    fn from(row: AddressRow) -> Self {
        Self {
            id: row.id,
            email: row.email,
            added_at: row.added_at.to_string(),
            last_notified_at: row.last_mailed_at.map(|at| at.to_string()),
            notify_count: row.mail_count,
            last_notify_state: row.state,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareDetail {
    #[serde(flatten)]
    pub share: ShareSummary,
    /// Root items in the order they were added. Files and folders that are
    /// being deleted are left out.
    pub items: Vec<ShareItem>,
    /// Addresses the link was sent to, oldest first.
    pub recipients: Vec<ShareRecipientView>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateShareRequest {
    #[schema(nullable = true, max_length = 255)]
    pub name: Option<String>,
    #[schema(nullable = true, max_length = 2000)]
    pub description: Option<String>,
    /// Absent or `null`: no expiry, unless the administrator set a maximum
    /// public link lifetime, in which case an expiry is required.
    #[schema(nullable = true, example = "2026-12-17T12:00:00.000Z")]
    pub expires_at: Option<String>,
    /// 8 to 256 characters. Stored only as an Argon2id hash.
    #[schema(nullable = true, min_length = 8, max_length = 256)]
    pub password: Option<String>,
    #[schema(nullable = true, minimum = 1)]
    pub max_views: Option<u32>,
    #[schema(nullable = true, minimum = 1)]
    pub max_downloads: Option<u32>,
    /// Show the owner's display name on the public page. Default `false`.
    #[schema(nullable = true)]
    pub show_owner: Option<bool>,
    /// Mail the owner when files are downloaded through the link. Default
    /// `false`.
    #[schema(nullable = true)]
    pub notify_on_download: Option<bool>,
    /// Delete the shared files and folders from My Files once the share
    /// expires; items also in another share that has not expired are kept.
    /// Needs `expiresAt`. Default `false`.
    #[schema(nullable = true)]
    pub delete_files_on_expiry: Option<bool>,
    /// Custom link segment, 3 to 64 of `A-Z a-z 0-9 _ -`, stored lowercase.
    /// Absent generates a random alias.
    #[schema(nullable = true, pattern = "^[A-Za-z0-9_-]{3,64}$")]
    pub alias: Option<String>,
    #[schema(value_type = Option<Vec<String>>, nullable = true)]
    pub file_ids: Option<Vec<Value>>,
    #[schema(value_type = Option<Vec<String>>, nullable = true)]
    pub folder_ids: Option<Vec<Value>>,
    /// Up to 20 e-mail addresses to send the link to; duplicates are merged.
    /// Each is mailed when a mail server is configured, otherwise stored as
    /// `skipped_no_smtp`.
    #[schema(value_type = Option<Vec<String>>, nullable = true, max_items = 20)]
    pub recipients: Option<Vec<Value>>,
}

impl JsonRequest for CreateShareRequest {
    const FIELDS: &'static [JsonField] = &[
        JsonField::optional("name", JsonKind::String),
        JsonField::optional("description", JsonKind::String),
        JsonField::optional("expiresAt", JsonKind::String),
        JsonField::optional("password", JsonKind::String),
        JsonField::optional("maxViews", JsonKind::Integer),
        JsonField::optional("maxDownloads", JsonKind::Integer),
        JsonField::optional("showOwner", JsonKind::Boolean),
        JsonField::optional("notifyOnDownload", JsonKind::Boolean),
        JsonField::optional("deleteFilesOnExpiry", JsonKind::Boolean),
        JsonField::optional("alias", JsonKind::String),
        JsonField::optional("fileIds", JsonKind::Array),
        JsonField::optional("folderIds", JsonKind::Array),
        JsonField::optional("recipients", JsonKind::Array),
    ];
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateShareRequest {
    /// Absent leaves it unchanged; `null` clears it.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = true, max_length = 255)]
    pub name: Option<Option<String>>,
    /// Absent leaves it unchanged; `null` clears it.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = true, max_length = 2000)]
    pub description: Option<Option<String>>,
    /// Absent leaves it unchanged; `null` removes the expiry (refused when a
    /// maximum public link lifetime is configured).
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = true)]
    pub expires_at: Option<Option<String>>,
    /// Absent leaves it unchanged; `null` removes the limit.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<u32>, nullable = true, minimum = 1)]
    pub max_views: Option<Option<u32>>,
    /// Absent leaves it unchanged; `null` removes the limit.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<u32>, nullable = true, minimum = 1)]
    pub max_downloads: Option<Option<u32>>,
    /// Turning a share off revokes every visitor grant.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<bool>, nullable = false)]
    pub is_active: Option<Option<bool>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<bool>, nullable = false)]
    pub show_owner: Option<Option<bool>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<bool>, nullable = false)]
    pub notify_on_download: Option<Option<bool>>,
    /// `true` needs an expiry, set here or already on the share. Removing the
    /// expiry turns this off.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<bool>, nullable = false)]
    pub delete_files_on_expiry: Option<Option<bool>>,
    /// A new link segment; the old link stops working and every visitor
    /// grant is revoked. `null` is not valid.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false, pattern = "^[A-Za-z0-9_-]{3,64}$")]
    pub alias: Option<Option<String>>,
}

impl JsonRequest for UpdateShareRequest {
    const FIELDS: &'static [JsonField] = &[
        JsonField::optional("name", JsonKind::String),
        JsonField::optional("description", JsonKind::String),
        JsonField::optional("expiresAt", JsonKind::String),
        JsonField::optional("maxViews", JsonKind::Integer),
        JsonField::optional("maxDownloads", JsonKind::Integer),
        JsonField::optional("isActive", JsonKind::Boolean),
        JsonField::optional("showOwner", JsonKind::Boolean),
        JsonField::optional("notifyOnDownload", JsonKind::Boolean),
        JsonField::optional("deleteFilesOnExpiry", JsonKind::Boolean),
        JsonField::optional("alias", JsonKind::String),
    ];
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetSharePasswordRequest {
    /// 8 to 256 characters. Replacing the password revokes every visitor grant.
    #[schema(min_length = 8, max_length = 256)]
    pub password: String,
}

impl JsonRequest for SetSharePasswordRequest {
    const FIELDS: &'static [JsonField] = &[JsonField::required("password", JsonKind::String)];
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddShareItemsRequest {
    #[schema(value_type = Option<Vec<String>>, nullable = true)]
    pub file_ids: Option<Vec<Value>>,
    #[schema(value_type = Option<Vec<String>>, nullable = true)]
    pub folder_ids: Option<Vec<Value>>,
}

impl JsonRequest for AddShareItemsRequest {
    const FIELDS: &'static [JsonField] = &[
        JsonField::optional("fileIds", JsonKind::Array),
        JsonField::optional("folderIds", JsonKind::Array),
    ];
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddShareRecipientsRequest {
    /// E-mail addresses; duplicates and addresses already on the share are
    /// merged. A share holds at most 20 recipients.
    #[schema(value_type = Vec<String>, min_items = 1, max_items = 20)]
    pub emails: Vec<Value>,
    /// Mail the newly added addresses. Default `true`.
    #[schema(nullable = true)]
    pub notify: Option<bool>,
}

impl JsonRequest for AddShareRecipientsRequest {
    const FIELDS: &'static [JsonField] = &[
        JsonField::required("emails", JsonKind::Array),
        JsonField::optional("notify", JsonKind::Boolean),
    ];
}

/// Addresses of a create or add request, checked against the per-share
/// limit by the caller.
pub fn parse_recipients(
    values: Vec<Value>,
    field: &'static str,
    allow_empty: bool,
) -> Result<Vec<Email>, ShareError> {
    let parsed = parse_addresses(values).map_err(|_| ShareError::invalid(&[field]))?;
    if parsed.is_empty() && !allow_empty {
        return Err(ShareError::invalid(&[field]));
    }
    Ok(parsed)
}

/// Validated item ids, duplicates removed, request order kept.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemSelection {
    pub files: Vec<FileId>,
    pub folders: Vec<FolderId>,
}

impl ItemSelection {
    pub fn parse(
        files: Option<Vec<Value>>,
        folders: Option<Vec<Value>>,
    ) -> Result<Self, ShareError> {
        let files = ids::<_>(files.unwrap_or_default(), "fileIds")?;
        let folders = ids::<_>(folders.unwrap_or_default(), "folderIds")?;
        let selection = Self { files, folders };
        if selection.is_empty() {
            return Err(ShareError::invalid(&["fileIds", "folderIds"]));
        }
        if selection.len() > MAX_ITEMS_PER_REQUEST {
            return Err(ShareError::TooManyItems);
        }
        Ok(selection)
    }

    pub fn len(&self) -> usize {
        self.files.len() + self.folders.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.folders.is_empty()
    }
}

fn ids<T: std::str::FromStr + PartialEq>(
    values: Vec<Value>,
    field: &'static str,
) -> Result<Vec<T>, ShareError> {
    let mut parsed: Vec<T> = Vec::with_capacity(values.len().min(MAX_ITEMS_PER_REQUEST + 1));
    for value in values {
        if parsed.len() > MAX_ITEMS_PER_REQUEST {
            return Err(ShareError::TooManyItems);
        }
        let Value::String(text) = value else {
            return Err(ShareError::invalid(&[field]));
        };
        // A malformed id cannot name an owned item: it answers like an unknown one.
        let id = text.parse::<T>().map_err(|_| match field {
            "fileIds" => ShareError::FileNotFound,
            _ => ShareError::FolderNotFound,
        })?;
        if !parsed.contains(&id) {
            parsed.push(id);
        }
    }
    Ok(parsed)
}

pub fn parse_name(name: Option<String>) -> Result<Option<String>, ShareError> {
    bounded_text(name, MAX_NAME_CHARS, "name")
}

pub fn parse_description(description: Option<String>) -> Result<Option<String>, ShareError> {
    bounded_text(description, MAX_DESCRIPTION_CHARS, "description")
}

fn bounded_text(
    text: Option<String>,
    max_chars: usize,
    field: &'static str,
) -> Result<Option<String>, ShareError> {
    let Some(text) = text else { return Ok(None) };
    let trimmed = text.trim();
    if trimmed.chars().any(is_forbidden_in_name) && field == "name" {
        return Err(ShareError::invalid(&[field]));
    }
    if trimmed.chars().count() > max_chars {
        return Err(ShareError::invalid(&[field]));
    }
    Ok((!trimmed.is_empty()).then(|| trimmed.to_owned()))
}

pub fn parse_alias(alias: &str) -> Result<Alias, ShareError> {
    let alias = Alias::parse(alias)
        .ok()
        .filter(Alias::has_plain_edges)
        .ok_or_else(|| ShareError::invalid(&["alias"]))?;
    // A reserved name answers like one already in use: from the user's side it
    // is taken, and the list of such names stays an implementation detail.
    if alias.is_reserved() {
        return Err(ShareError::AliasTaken);
    }
    Ok(alias)
}

pub fn parse_limit(limit: Option<u32>, field: &'static str) -> Result<Option<i64>, ShareError> {
    match limit {
        None => Ok(None),
        Some(0) => Err(ShareError::invalid(&[field])),
        Some(limit) if limit > MAX_LIMIT => Err(ShareError::invalid(&[field])),
        Some(limit) => Ok(Some(i64::from(limit))),
    }
}

/// Accepts any RFC 3339 instant and stores it as the canonical UTC
/// millisecond timestamp.
pub fn parse_expiry(raw: &str) -> Result<Timestamp, ShareError> {
    let parsed = time::OffsetDateTime::parse(raw, &time::format_description::well_known::Rfc3339)
        .map_err(|_| ShareError::invalid(&["expiresAt"]))?;
    Timestamp::try_from(parsed).map_err(|_| ShareError::invalid(&["expiresAt"]))
}

/// Length is counted in characters for the minimum (what the user typed) and
/// in bytes for the maximum (what Argon2 hashes). A link password needs at
/// least one letter and one digit; comparison stays case-sensitive.
/// `min_chars` is the administrator's setting, never below
/// [`MIN_PASSWORD_CHARS`].
pub fn check_password(password: &str, min_chars: usize) -> Result<(), ShareError> {
    let chars = password.chars().count();
    if chars < min_chars.max(MIN_PASSWORD_CHARS)
        || password.len() > MAX_PASSWORD_BYTES
        || password.chars().any(char::is_control)
        || !password.chars().any(char::is_alphabetic)
        || !password.chars().any(|c| c.is_ascii_digit())
    {
        return Err(ShareError::invalid(&["password"]));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewShare {
    pub name: Option<String>,
    pub description: Option<String>,
    pub expires_at: Option<Timestamp>,
    pub password: Option<String>,
    pub max_views: Option<i64>,
    pub max_downloads: Option<i64>,
    pub show_owner: bool,
    pub notify_downloads: bool,
    pub delete_on_expiry: bool,
    pub alias: Option<Alias>,
    pub items: ItemSelection,
    pub recipients: Vec<Email>,
}

impl NewShare {
    pub fn parse(request: CreateShareRequest) -> Result<Self, ShareError> {
        if let Some(password) = &request.password {
            check_password(password, MIN_PASSWORD_CHARS)?;
        }
        let delete_on_expiry = request.delete_files_on_expiry.unwrap_or(false);
        if delete_on_expiry && request.expires_at.is_none() {
            return Err(ShareError::invalid(&["deleteFilesOnExpiry"]));
        }
        Ok(Self {
            name: parse_name(request.name)?,
            description: parse_description(request.description)?,
            expires_at: request
                .expires_at
                .as_deref()
                .map(parse_expiry)
                .transpose()?,
            password: request.password,
            max_views: parse_limit(request.max_views, "maxViews")?,
            max_downloads: parse_limit(request.max_downloads, "maxDownloads")?,
            show_owner: request.show_owner.unwrap_or(false),
            notify_downloads: request.notify_on_download.unwrap_or(false),
            delete_on_expiry,
            alias: request.alias.as_deref().map(parse_alias).transpose()?,
            items: ItemSelection::parse(request.file_ids, request.folder_ids)?,
            recipients: parse_recipients(
                request.recipients.unwrap_or_default(),
                "recipients",
                true,
            )?,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShareChange {
    pub name: Option<Option<String>>,
    pub description: Option<Option<String>>,
    pub expires_at: Option<Option<Timestamp>>,
    pub max_views: Option<Option<i64>>,
    pub max_downloads: Option<Option<i64>>,
    pub is_active: Option<bool>,
    pub show_owner: Option<bool>,
    pub notify_downloads: Option<bool>,
    pub delete_on_expiry: Option<bool>,
    pub alias: Option<Alias>,
}

impl ShareChange {
    pub fn parse(request: UpdateShareRequest) -> Result<Self, ShareError> {
        let required = |value: Option<Option<bool>>, field| match value {
            Some(None) => Err(ShareError::invalid(&[field])),
            other => Ok(other.flatten()),
        };
        let alias = match request.alias {
            None => None,
            Some(None) => return Err(ShareError::invalid(&["alias"])),
            Some(Some(raw)) => Some(parse_alias(&raw)?),
        };
        let change = Self {
            name: request.name.map(parse_name).transpose()?,
            description: request.description.map(parse_description).transpose()?,
            expires_at: request
                .expires_at
                .map(|raw| raw.as_deref().map(parse_expiry).transpose())
                .transpose()?,
            max_views: request
                .max_views
                .map(|limit| parse_limit(limit, "maxViews"))
                .transpose()?,
            max_downloads: request
                .max_downloads
                .map(|limit| parse_limit(limit, "maxDownloads"))
                .transpose()?,
            is_active: required(request.is_active, "isActive")?,
            show_owner: required(request.show_owner, "showOwner")?,
            notify_downloads: required(request.notify_on_download, "notifyOnDownload")?,
            delete_on_expiry: required(request.delete_files_on_expiry, "deleteFilesOnExpiry")?,
            alias,
        };
        if change == Self::default() {
            return Err(ShareError::invalid(&[
                "name",
                "description",
                "expiresAt",
                "maxViews",
                "maxDownloads",
                "isActive",
                "showOwner",
                "notifyOnDownload",
                "deleteFilesOnExpiry",
                "alias",
            ]));
        }
        Ok(change)
    }

    /// The request members that were present, for the audit trail.
    pub fn fields(&self) -> Vec<&'static str> {
        let mut fields = Vec::new();
        let mut mark = |present: bool, name: &'static str| {
            if present {
                fields.push(name);
            }
        };
        mark(self.name.is_some(), "name");
        mark(self.description.is_some(), "description");
        mark(self.expires_at.is_some(), "expiresAt");
        mark(self.max_views.is_some(), "maxViews");
        mark(self.max_downloads.is_some(), "maxDownloads");
        mark(self.is_active.is_some(), "isActive");
        mark(self.show_owner.is_some(), "showOwner");
        mark(self.notify_downloads.is_some(), "notifyOnDownload");
        mark(self.delete_on_expiry.is_some(), "deleteFilesOnExpiry");
        mark(self.alias.is_some(), "alias");
        fields
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_share_name_refuses_bidi_and_zero_width_characters() {
        assert_eq!(
            parse_name(Some(" Q4 plan ".to_owned())).unwrap().as_deref(),
            Some("Q4 plan")
        );
        for hostile in [
            "invoice\u{202e}fdp.exe",
            "a\u{2066}b\u{2069}",
            "a\u{200b}b",
            "a\u{200d}b",
            "a\u{200e}b",
            "a\u{061c}b",
            "a\u{2060}b",
            "a\u{feff}b",
        ] {
            assert!(parse_name(Some(hostile.to_owned())).is_err(), "{hostile:?}");
        }
    }

    #[test]
    fn unit_share_password_bounds() {
        assert!(check_password("abc1234", 8).is_err());
        assert!(check_password("abcd1234", 8).is_ok());
        assert!(check_password("şifre123", 8).is_ok());
        assert!(check_password(&format!("1{}", "a".repeat(255)), 8).is_ok());
        assert!(check_password(&format!("1{}", "a".repeat(256)), 8).is_err());
        assert!(check_password("abc\u{0000}defg1", 8).is_err());
        // Letters and digits are both required.
        assert!(check_password("12345678", 8).is_err());
        assert!(check_password("abcdefgh", 8).is_err());
        // The administrator's minimum applies, never below eight.
        assert!(check_password("abcd1234", 10).is_err());
        assert!(check_password("abcde12345", 10).is_ok());
        assert!(check_password("abc1234", 4).is_err());
    }

    #[test]
    fn unit_share_expiry_is_normalized_to_utc_milliseconds() {
        let at = parse_expiry("2026-12-17T15:00:00.123456+03:00").unwrap();
        assert_eq!(at.to_string(), "2026-12-17T12:00:00.123Z");
        assert!(parse_expiry("2026-12-17").is_err());
        assert!(parse_expiry("tomorrow").is_err());
    }

    #[test]
    fn unit_share_limits_reject_zero_and_huge() {
        assert_eq!(parse_limit(None, "maxViews").unwrap(), None);
        assert_eq!(parse_limit(Some(1), "maxViews").unwrap(), Some(1));
        assert!(parse_limit(Some(0), "maxViews").is_err());
        assert!(parse_limit(Some(MAX_LIMIT + 1), "maxViews").is_err());
    }

    #[test]
    fn unit_share_text_is_trimmed_and_empty_clears() {
        assert_eq!(
            parse_name(Some("  Q4  ".into())).unwrap().as_deref(),
            Some("Q4")
        );
        assert_eq!(parse_name(Some("   ".into())).unwrap(), None);
        assert!(parse_name(Some("a\nb".into())).is_err());
        assert!(parse_name(Some("x".repeat(256))).is_err());
        assert!(parse_description(Some("a\nb".into())).unwrap().is_some());
    }

    #[test]
    fn unit_share_selection_requires_items_and_dedups() {
        let id = "0192f3a1-0000-7000-8000-000000000001";
        let selection =
            ItemSelection::parse(Some(vec![Value::from(id), Value::from(id)]), None).unwrap();
        assert_eq!(selection.files.len(), 1);
        assert!(matches!(
            ItemSelection::parse(None, Some(vec![])),
            Err(ShareError::Invalid { .. })
        ));
        assert!(matches!(
            ItemSelection::parse(Some(vec![Value::from(7)]), None),
            Err(ShareError::Invalid { .. })
        ));
        assert!(matches!(
            ItemSelection::parse(Some(vec![Value::from("nope")]), None),
            Err(ShareError::FileNotFound)
        ));
    }

    #[test]
    fn unit_share_state_precedence() {
        let now: Timestamp = "2026-12-10T12:00:00.000Z".parse().unwrap();
        let earlier: Timestamp = "2026-12-09T12:00:00.000Z".parse().unwrap();
        let base = ShareRecord {
            id: "0192f3a1-0000-7000-8000-000000000001".parse().unwrap(),
            alias: "abc".into(),
            name: None,
            description: None,
            password_protected: false,
            expires_at: None,
            max_views: Some(2),
            max_downloads: None,
            view_count: 0,
            download_count: 0,
            is_active: true,
            suspended: false,
            show_owner: false,
            notify_downloads: false,
            delete_on_expiry: false,
            item_count: 1,
            created_at: earlier,
            updated_at: earlier,
            last_accessed_at: None,
        };
        assert_eq!(base.state(now), ShareState::Active);
        let exhausted = ShareRecord {
            view_count: 2,
            ..base.clone()
        };
        assert_eq!(exhausted.state(now), ShareState::Exhausted);
        let expired = ShareRecord {
            expires_at: Some(now),
            ..exhausted.clone()
        };
        assert_eq!(expired.state(now), ShareState::Expired);
        let inactive = ShareRecord {
            is_active: false,
            ..expired.clone()
        };
        assert_eq!(inactive.state(now), ShareState::Inactive);
        let suspended = ShareRecord {
            suspended: true,
            ..inactive
        };
        assert_eq!(suspended.state(now), ShareState::Suspended);
    }

    #[test]
    fn unit_share_change_requires_a_member_and_lists_fields() {
        let parse = |value: Value| {
            ShareChange::parse(serde_json::from_value::<UpdateShareRequest>(value).unwrap())
        };
        assert!(parse(serde_json::json!({})).is_err());
        assert!(parse(serde_json::json!({ "alias": null })).is_err());
        assert!(parse(serde_json::json!({ "isActive": null })).is_err());
        assert_eq!(
            parse(serde_json::json!({ "name": null })).unwrap().fields(),
            ["name"]
        );
        let change = parse(serde_json::json!({ "isActive": false, "alias": "Q4-Report" })).unwrap();
        assert_eq!(change.fields(), ["isActive", "alias"]);
        assert_eq!(change.alias.unwrap().as_str(), "q4-report");
        let change = parse(serde_json::json!({ "expiresAt": null, "maxViews": null })).unwrap();
        assert_eq!(change.expires_at, Some(None));
        assert_eq!(change.max_views, Some(None));
    }
}
