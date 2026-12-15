use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::Duration;
use utoipa::ToSchema;

use crate::domain::alias::Alias;
use crate::domain::bytes::ByteSize;
use crate::domain::email::Email;
use crate::domain::id::Id;
use crate::domain::naming::NameCandidate;
use crate::domain::time::Timestamp;
use crate::features::email::link_mail::{parse_addresses, AddressRow, LinkMailState};
use crate::features::settings::model::SenderFieldPolicy;
use crate::features::users::model::UserId;
use crate::infra::http::json::{present, JsonField, JsonKind, JsonRequest};

use super::error::ReverseShareError;

pub use crate::features::transfers::model::UploadSessionId;

pub const MAX_NAME_CHARS: usize = 255;
pub const MAX_DESCRIPTION_CHARS: usize = 2000;
pub const MIN_PASSWORD_CHARS: usize = 8;
pub const MAX_PASSWORD_BYTES: usize = 256;
pub const PUBLIC_ID_LEN: usize = 24;
/// Extensions one link may allow; the stored JSON array stays far below
/// the 2 048-byte column bound.
pub const MAX_EXTENSIONS: usize = 50;
pub const MAX_EXTENSION_CHARS: usize = 20;
pub const MAX_LIMIT: u32 = 1_000_000_000;
pub const MAX_UPLOADER_NAME_CHARS: usize = 100;
pub const MAX_SUBMISSION_DESCRIPTION_CHARS: usize = 2000;
/// Life of an anonymous upload session; activity slides it forward.
pub const UPLOAD_SESSION_LIFETIME: Duration = Duration::hours(24);
/// Failed password attempts per link, across all clients, per window.
/// Wrong passwords a link accepts from all clients together per window.
pub const PASSWORD_FAILURE_BUDGET: i64 = 20;
pub const PASSWORD_FAILURE_WINDOW: Duration = Duration::hours(1);
/// Wrong passwords one client address may send to one link per window.
pub const CLIENT_FAILURE_BUDGET: i64 = 5;
pub const CLIENT_FAILURE_WINDOW: Duration = Duration::minutes(15);
/// Received files removed per transaction when a link is deleted.
pub const DELETE_BATCH: usize = 200;
/// The cookie carrying an upload session, one per reverse share.
pub const COOKIE_PREFIX: &str = "palmyra_rs_";

pub enum ReverseShareTag {}
pub type ReverseShareId = Id<ReverseShareTag>;

pub enum ReceivedFileTag {}
pub type ReceivedFileId = Id<ReceivedFileTag>;

pub enum PasswordFailureTag {}
pub type PasswordFailureId = Id<PasswordFailureTag>;

pub enum ReverseShareInviteTag {}
pub type ReverseShareInviteId = Id<ReverseShareInviteTag>;

/// An address the owner invited to upload through the link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReverseShareInviteView {
    pub id: String,
    pub email: String,
    pub invited_at: String,
    /// When the last invitation mail was queued; `null` when none was.
    #[schema(required = true)]
    pub last_sent_at: Option<String>,
    #[schema(minimum = 0)]
    pub send_count: i64,
    #[schema(required = true)]
    pub last_send_state: Option<LinkMailState>,
}

impl From<AddressRow> for ReverseShareInviteView {
    fn from(row: AddressRow) -> Self {
        Self {
            id: row.id,
            email: row.email,
            invited_at: row.added_at.to_string(),
            last_sent_at: row.last_mailed_at.map(|at| at.to_string()),
            send_count: row.mail_count,
            last_send_state: row.state,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InviteToReverseShareRequest {
    /// E-mail addresses to invite; duplicates are merged. A link holds at
    /// most 20 invited addresses.
    #[schema(value_type = Vec<String>, min_items = 1, max_items = 20)]
    pub emails: Vec<Value>,
}

impl JsonRequest for InviteToReverseShareRequest {
    const FIELDS: &'static [JsonField] = &[JsonField::required("emails", JsonKind::Array)];
}

impl InviteToReverseShareRequest {
    pub fn addresses(self) -> Result<Vec<Email>, ReverseShareError> {
        let parsed =
            parse_addresses(self.emails).map_err(|_| ReverseShareError::invalid(&["emails"]))?;
        if parsed.is_empty() {
            return Err(ReverseShareError::invalid(&["emails"]));
        }
        Ok(parsed)
    }
}

pub fn cookie_name(public_id: &str) -> String {
    format!("{COOKIE_PREFIX}{public_id}")
}

/// Whether an uploader field is asked for on the public page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum FieldPolicy {
    Hidden,
    Optional,
    Required,
}

impl FieldPolicy {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hidden => "hidden",
            Self::Optional => "optional",
            Self::Required => "required",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "hidden" => Some(Self::Hidden),
            "optional" => Some(Self::Optional),
            "required" => Some(Self::Required),
            _ => None,
        }
    }
}

impl From<SenderFieldPolicy> for FieldPolicy {
    fn from(policy: SenderFieldPolicy) -> Self {
        match policy {
            SenderFieldPolicy::Hidden => Self::Hidden,
            SenderFieldPolicy::Optional => Self::Optional,
            SenderFieldPolicy::Required => Self::Required,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ReverseShareLayout {
    Standard,
    Hero,
}

impl ReverseShareLayout {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Hero => "hero",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "standard" => Some(Self::Standard),
            "hero" => Some(Self::Hero),
            _ => None,
        }
    }
}

/// Lifecycle state seen by the owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ReverseShareState {
    Active,
    Inactive,
    Expired,
    Suspended,
}

#[derive(Debug, Clone)]
pub struct ReverseShareRecord {
    pub id: ReverseShareId,
    pub owner: UserId,
    pub public_id: String,
    pub alias: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub password_hash: Option<String>,
    pub is_active: bool,
    pub suspended_reason: Option<String>,
    pub expires_at: Option<Timestamp>,
    pub max_files: Option<i64>,
    pub max_file_size_bytes: Option<i64>,
    pub max_total_bytes: Option<i64>,
    pub allowed_extensions: Option<Vec<String>>,
    pub name_field: FieldPolicy,
    pub email_field: FieldPolicy,
    pub description_field: FieldPolicy,
    pub layout: ReverseShareLayout,
    pub notify_owner: bool,
    pub file_count: i64,
    pub total_bytes: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl ReverseShareRecord {
    pub fn state(&self, now: Timestamp) -> ReverseShareState {
        if self.suspended_reason.is_some() {
            ReverseShareState::Suspended
        } else if !self.is_active {
            ReverseShareState::Inactive
        } else if self.expires_at.is_some_and(|at| at <= now) {
            ReverseShareState::Expired
        } else {
            ReverseShareState::Active
        }
    }
}

/// The SQL twin of `ReverseShareRecord::state(now) == ReverseShareState::Active`
/// over the `reverse_shares` row aliased `$link`, with `$now` the canonical
/// timestamp text. Keep both in step.
macro_rules! reverse_share_active_sql {
    ($link:literal, $now:literal) => {
        concat!(
            "(",
            $link,
            ".suspended_reason IS NULL AND ",
            $link,
            ".is_active = 1 AND (",
            $link,
            ".expires_at IS NULL OR ",
            $link,
            ".expires_at > ",
            $now,
            "))"
        )
    };
}

pub(crate) use reverse_share_active_sql;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReverseShareView {
    pub id: String,
    /// The link segment: `/r/{alias}`.
    pub alias: String,
    #[schema(required = true)]
    pub name: Option<String>,
    #[schema(required = true)]
    pub description: Option<String>,
    pub state: ReverseShareState,
    pub is_active: bool,
    pub password_protected: bool,
    #[schema(required = true)]
    pub expires_at: Option<String>,
    /// Files the link accepts in total; `null` for no limit.
    #[schema(required = true, minimum = 1)]
    pub max_files: Option<i64>,
    /// Largest accepted file in bytes; `null` uses only the instance limit.
    #[schema(required = true, minimum = 1)]
    pub max_file_size_bytes: Option<i64>,
    /// Bytes the link accepts in total, counting files still uploading;
    /// `null` for no limit.
    #[schema(required = true, minimum = 1)]
    pub max_total_bytes: Option<i64>,
    /// Accepted extensions, lowercase and without the dot; `null` accepts every type.
    #[schema(required = true)]
    pub allowed_extensions: Option<Vec<String>>,
    pub name_field: FieldPolicy,
    pub email_field: FieldPolicy,
    pub description_field: FieldPolicy,
    pub layout: ReverseShareLayout,
    pub notify_owner: bool,
    /// Files received through the link and still kept.
    #[schema(minimum = 0)]
    pub file_count: i64,
    #[schema(minimum = 0)]
    pub total_bytes: i64,
    pub created_at: String,
    pub updated_at: String,
}

impl ReverseShareView {
    pub fn new(record: ReverseShareRecord, now: Timestamp) -> Self {
        let state = record.state(now);
        Self {
            id: record.id.to_string(),
            alias: record.alias,
            name: record.name,
            description: record.description,
            state,
            is_active: record.is_active,
            password_protected: record.password_hash.is_some(),
            expires_at: record.expires_at.map(|at| at.to_string()),
            max_files: record.max_files,
            max_file_size_bytes: record.max_file_size_bytes,
            max_total_bytes: record.max_total_bytes,
            allowed_extensions: record.allowed_extensions,
            name_field: record.name_field,
            email_field: record.email_field,
            description_field: record.description_field,
            layout: record.layout,
            notify_owner: record.notify_owner,
            file_count: record.file_count,
            total_bytes: record.total_bytes,
            created_at: record.created_at.to_string(),
            updated_at: record.updated_at.to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ReceivedFileRecord {
    pub id: ReceivedFileId,
    pub name: String,
    pub directory: String,
    pub description: Option<String>,
    pub size_bytes: i64,
    pub mime_type: String,
    pub uploader_name: Option<String>,
    pub uploader_email: Option<String>,
    pub received_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReceivedFileView {
    pub id: String,
    pub name: String,
    /// The folder the file was in below the uploaded folder's parent,
    /// `/`-separated (`Brochure/Links`); empty for a file sent on its own.
    #[schema(example = "Brochure/Links")]
    pub directory: String,
    /// The note the uploader left with the submission.
    #[schema(required = true)]
    pub description: Option<String>,
    #[schema(minimum = 0)]
    pub size_bytes: i64,
    /// The content type Palmyra detected when the file was stored.
    pub content_type: String,
    #[schema(required = true)]
    pub uploader_name: Option<String>,
    #[schema(required = true)]
    pub uploader_email: Option<String>,
    pub received_at: String,
}

impl From<ReceivedFileRecord> for ReceivedFileView {
    fn from(record: ReceivedFileRecord) -> Self {
        Self {
            id: record.id.to_string(),
            name: record.name,
            directory: record.directory,
            description: record.description,
            size_bytes: record.size_bytes,
            content_type: record.mime_type,
            uploader_name: record.uploader_name,
            uploader_email: record.uploader_email,
            received_at: record.received_at.to_string(),
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateReverseShareRequest {
    #[schema(nullable = true, max_length = 255)]
    pub name: Option<String>,
    #[schema(nullable = true, max_length = 2000)]
    pub description: Option<String>,
    /// Absent or `null`: the administrator's default lifetime, if any.
    #[schema(nullable = true, example = "2026-12-17T12:00:00.000Z")]
    pub expires_at: Option<String>,
    /// 8 to 256 characters. Stored only as an Argon2id hash.
    #[schema(nullable = true, min_length = 8, max_length = 256)]
    pub password: Option<String>,
    /// Absent uses the administrator's default.
    #[schema(nullable = true, minimum = 1)]
    pub max_files: Option<u32>,
    /// Absent uses the administrator's default.
    #[schema(nullable = true, minimum = 1)]
    pub max_file_size_bytes: Option<u64>,
    /// Bytes the link accepts in total. Absent uses the administrator's
    /// default (`reverseShareDefaultMaxTotalBytes`); `null` means no limit.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<u64>, nullable = true, minimum = 1)]
    pub max_total_bytes: Option<Option<u64>>,
    /// Up to 50 extensions such as `pdf` or `.JPG`; stored lowercase without the dot.
    #[schema(nullable = true)]
    pub allowed_extensions: Option<Vec<String>>,
    #[schema(nullable = true)]
    pub name_field: Option<FieldPolicy>,
    #[schema(nullable = true)]
    pub email_field: Option<FieldPolicy>,
    #[schema(nullable = true)]
    pub description_field: Option<FieldPolicy>,
    #[schema(nullable = true)]
    pub layout: Option<ReverseShareLayout>,
    /// Email the owner when an uploader finishes. Absent uses the administrator's default.
    #[schema(nullable = true)]
    pub notify_owner: Option<bool>,
    /// Default `true`.
    #[schema(nullable = true)]
    pub is_active: Option<bool>,
    /// Custom link segment, 3 to 64 of `A-Z a-z 0-9 _ -`, stored lowercase.
    #[schema(nullable = true, pattern = "^[A-Za-z0-9_-]{3,64}$")]
    pub alias: Option<String>,
}

impl JsonRequest for CreateReverseShareRequest {
    const FIELDS: &'static [JsonField] = &[
        JsonField::optional("name", JsonKind::String),
        JsonField::optional("description", JsonKind::String),
        JsonField::optional("expiresAt", JsonKind::String),
        JsonField::optional("password", JsonKind::String),
        JsonField::optional("maxFiles", JsonKind::Integer),
        JsonField::optional("maxFileSizeBytes", JsonKind::Integer),
        JsonField::optional("maxTotalBytes", JsonKind::Integer),
        JsonField::optional("allowedExtensions", JsonKind::Array),
        JsonField::optional("nameField", JsonKind::String),
        JsonField::optional("emailField", JsonKind::String),
        JsonField::optional("descriptionField", JsonKind::String),
        JsonField::optional("layout", JsonKind::String),
        JsonField::optional("notifyOwner", JsonKind::Boolean),
        JsonField::optional("isActive", JsonKind::Boolean),
        JsonField::optional("alias", JsonKind::String),
    ];
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateReverseShareRequest {
    /// Absent leaves it unchanged; `null` clears it.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = true, max_length = 255)]
    pub name: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = true, max_length = 2000)]
    pub description: Option<Option<String>>,
    /// `null` removes the expiry.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = true)]
    pub expires_at: Option<Option<String>>,
    /// `null` removes the limit.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<u32>, nullable = true, minimum = 1)]
    pub max_files: Option<Option<u32>>,
    /// `null` removes the link's own limit.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<u64>, nullable = true, minimum = 1)]
    pub max_file_size_bytes: Option<Option<u64>>,
    /// `null` removes the total size limit.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<u64>, nullable = true, minimum = 1)]
    pub max_total_bytes: Option<Option<u64>>,
    /// `null` accepts every type.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<Vec<String>>, nullable = true)]
    pub allowed_extensions: Option<Option<Vec<String>>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<FieldPolicy>, nullable = false)]
    pub name_field: Option<Option<FieldPolicy>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<FieldPolicy>, nullable = false)]
    pub email_field: Option<Option<FieldPolicy>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<FieldPolicy>, nullable = false)]
    pub description_field: Option<Option<FieldPolicy>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<ReverseShareLayout>, nullable = false)]
    pub layout: Option<Option<ReverseShareLayout>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<bool>, nullable = false)]
    pub notify_owner: Option<Option<bool>>,
    /// Turning a link off ends every open upload session at once.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<bool>, nullable = false)]
    pub is_active: Option<Option<bool>>,
    /// A new link segment; the old link stops working and every open upload
    /// session ends. `null` is not valid.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false, pattern = "^[A-Za-z0-9_-]{3,64}$")]
    pub alias: Option<Option<String>>,
}

impl JsonRequest for UpdateReverseShareRequest {
    const FIELDS: &'static [JsonField] = &[
        JsonField::optional("name", JsonKind::String),
        JsonField::optional("description", JsonKind::String),
        JsonField::optional("expiresAt", JsonKind::String),
        JsonField::optional("maxFiles", JsonKind::Integer),
        JsonField::optional("maxFileSizeBytes", JsonKind::Integer),
        JsonField::optional("maxTotalBytes", JsonKind::Integer),
        JsonField::optional("allowedExtensions", JsonKind::Array),
        JsonField::optional("nameField", JsonKind::String),
        JsonField::optional("emailField", JsonKind::String),
        JsonField::optional("descriptionField", JsonKind::String),
        JsonField::optional("layout", JsonKind::String),
        JsonField::optional("notifyOwner", JsonKind::Boolean),
        JsonField::optional("isActive", JsonKind::Boolean),
        JsonField::optional("alias", JsonKind::String),
    ];
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetReverseSharePasswordRequest {
    /// 8 to 256 characters. Replacing the password ends every open upload session.
    #[schema(min_length = 8, max_length = 256)]
    pub password: String,
}

impl JsonRequest for SetReverseSharePasswordRequest {
    const FIELDS: &'static [JsonField] = &[JsonField::required("password", JsonKind::String)];
}

/// The My Files file a received file became.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MovedFileView {
    pub file_id: String,
    pub name: String,
    /// The folder the file landed in: below the destination, the folder tree
    /// it was uploaded in. `null` for the My Files root.
    #[schema(required = true)]
    pub folder_id: Option<String>,
    #[schema(minimum = 0)]
    pub size_bytes: i64,
    /// The stored name when a sibling already had the received name; otherwise `null`.
    #[schema(required = true)]
    pub renamed_to: Option<String>,
}

/// What moving every received file of a link did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MovedFilesView {
    #[schema(minimum = 0)]
    pub moved: u64,
    /// How many got a numbered name because a sibling already had theirs.
    #[schema(minimum = 0)]
    pub renamed: u64,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MoveReceivedFilesRequest {
    /// The My Files folder the files land in, each below it in the folder
    /// tree it was uploaded in; `null` or absent is the My Files root.
    #[schema(nullable = true)]
    pub folder_id: Option<String>,
}

impl JsonRequest for MoveReceivedFilesRequest {
    const FIELDS: &'static [JsonField] = &[JsonField::optional("folderId", JsonKind::String)];
}

pub fn parse_name(name: Option<String>) -> Result<Option<String>, ReverseShareError> {
    bounded_text(name, MAX_NAME_CHARS, "name", false)
}

pub fn parse_description(description: Option<String>) -> Result<Option<String>, ReverseShareError> {
    bounded_text(description, MAX_DESCRIPTION_CHARS, "description", true)
}

pub fn bounded_text(
    text: Option<String>,
    max_chars: usize,
    field: &'static str,
    multiline: bool,
) -> Result<Option<String>, ReverseShareError> {
    let Some(text) = text else { return Ok(None) };
    let trimmed = text.trim();
    let control = trimmed.chars().any(|c| {
        (c.is_control() && !(multiline && matches!(c, '\n' | '\r' | '\t')))
            || crate::domain::naming::is_invisible_format(c)
    });
    if control || trimmed.chars().count() > max_chars {
        return Err(ReverseShareError::invalid(&[field]));
    }
    Ok((!trimmed.is_empty()).then(|| trimmed.to_owned()))
}

/// Aliases starting with two hyphens are kept for links being deleted.
pub fn parse_alias(alias: &str) -> Result<Alias, ReverseShareError> {
    if alias.starts_with("--") {
        return Err(ReverseShareError::invalid(&["alias"]));
    }
    let alias = Alias::parse(alias)
        .ok()
        .filter(Alias::has_plain_edges)
        .ok_or_else(|| ReverseShareError::invalid(&["alias"]))?;
    // A reserved name answers like one already in use: from the user's side it
    // is taken, and the list of such names stays an implementation detail.
    if alias.is_reserved() {
        return Err(ReverseShareError::AliasTaken);
    }
    Ok(alias)
}

pub fn parse_limit(
    limit: Option<u32>,
    field: &'static str,
) -> Result<Option<i64>, ReverseShareError> {
    match limit {
        None => Ok(None),
        Some(0) => Err(ReverseShareError::invalid(&[field])),
        Some(limit) if limit > MAX_LIMIT => Err(ReverseShareError::invalid(&[field])),
        Some(limit) => Ok(Some(i64::from(limit))),
    }
}

pub fn parse_size(size: Option<u64>) -> Result<Option<i64>, ReverseShareError> {
    parse_bytes(size, "maxFileSizeBytes")
}

/// A positive byte count no larger than the JSON-safe integer range.
pub fn parse_bytes(
    size: Option<u64>,
    field: &'static str,
) -> Result<Option<i64>, ReverseShareError> {
    const MAX_SAFE: u64 = (1 << 53) - 1;
    match size {
        None => Ok(None),
        Some(0) => Err(ReverseShareError::invalid(&[field])),
        Some(size) if size > MAX_SAFE => Err(ReverseShareError::invalid(&[field])),
        Some(size) => ByteSize::try_from(size)
            .map(|size| Some(size.to_i64()))
            .map_err(|_| ReverseShareError::invalid(&[field])),
    }
}

/// Lowercase, without a leading dot, de-duplicated in request order. An
/// empty list is stored as "every type".
pub fn parse_extensions(
    extensions: Option<Vec<String>>,
) -> Result<Option<Vec<String>>, ReverseShareError> {
    let Some(extensions) = extensions else {
        return Ok(None);
    };
    if extensions.len() > MAX_EXTENSIONS {
        return Err(ReverseShareError::invalid(&["allowedExtensions"]));
    }
    let mut parsed: Vec<String> = Vec::with_capacity(extensions.len());
    for raw in extensions {
        let trimmed = raw.trim();
        let bare = trimmed.strip_prefix('.').unwrap_or(trimmed).to_lowercase();
        let valid = !bare.is_empty()
            && bare.chars().count() <= MAX_EXTENSION_CHARS
            && bare
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '+'));
        if !valid {
            return Err(ReverseShareError::invalid(&["allowedExtensions"]));
        }
        if !parsed.contains(&bare) {
            parsed.push(bare);
        }
    }
    Ok((!parsed.is_empty()).then_some(parsed))
}

/// Accepts any RFC 3339 instant and stores it as the canonical UTC
/// millisecond timestamp.
pub fn parse_expiry(raw: &str) -> Result<Timestamp, ReverseShareError> {
    let parsed = time::OffsetDateTime::parse(raw, &time::format_description::well_known::Rfc3339)
        .map_err(|_| ReverseShareError::invalid(&["expiresAt"]))?;
    Timestamp::try_from(parsed).map_err(|_| ReverseShareError::invalid(&["expiresAt"]))
}

/// Length is counted in characters for the minimum (what the user typed) and
/// in bytes for the maximum (what Argon2 hashes). A link password needs at
/// least one letter and one digit; comparison stays case-sensitive.
/// `min_chars` is the administrator's setting, never below
/// [`MIN_PASSWORD_CHARS`].
pub fn check_password(password: &str, min_chars: usize) -> Result<(), ReverseShareError> {
    if password.chars().count() < min_chars.max(MIN_PASSWORD_CHARS)
        || password.len() > MAX_PASSWORD_BYTES
        || password.chars().any(char::is_control)
        || !password.chars().any(char::is_alphabetic)
        || !password.chars().any(|c| c.is_ascii_digit())
    {
        return Err(ReverseShareError::invalid(&["password"]));
    }
    Ok(())
}

/// The final name's extension against the link's allow-list.
pub fn extension_allowed(allowed: Option<&[String]>, name: &NameCandidate) -> bool {
    match allowed {
        None => true,
        Some(list) => {
            let extension = name.extension();
            !extension.is_empty() && list.contains(&extension)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewReverseShare {
    pub name: Option<String>,
    pub description: Option<String>,
    pub expires_at: Option<Timestamp>,
    pub password: Option<String>,
    pub max_files: Option<i64>,
    pub max_file_size_bytes: Option<i64>,
    /// `None`: absent, take the administrator's default. `Some(None)`: no limit.
    pub max_total_bytes: Option<Option<i64>>,
    pub allowed_extensions: Option<Vec<String>>,
    pub name_field: Option<FieldPolicy>,
    pub email_field: Option<FieldPolicy>,
    pub description_field: Option<FieldPolicy>,
    pub layout: ReverseShareLayout,
    pub notify_owner: Option<bool>,
    pub is_active: bool,
    pub alias: Option<Alias>,
    /// Whether the request named the member at all, so that an absent member
    /// takes the administrator's default.
    pub max_files_given: bool,
    pub max_file_size_given: bool,
}

impl NewReverseShare {
    pub fn parse(request: CreateReverseShareRequest) -> Result<Self, ReverseShareError> {
        if let Some(password) = &request.password {
            check_password(password, MIN_PASSWORD_CHARS)?;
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
            max_files_given: request.max_files.is_some(),
            max_file_size_given: request.max_file_size_bytes.is_some(),
            max_files: parse_limit(request.max_files, "maxFiles")?,
            max_file_size_bytes: parse_size(request.max_file_size_bytes)?,
            max_total_bytes: request
                .max_total_bytes
                .map(|size| parse_bytes(size, "maxTotalBytes"))
                .transpose()?,
            allowed_extensions: parse_extensions(request.allowed_extensions)?,
            name_field: request.name_field,
            email_field: request.email_field,
            description_field: request.description_field,
            layout: request.layout.unwrap_or(ReverseShareLayout::Standard),
            notify_owner: request.notify_owner,
            is_active: request.is_active.unwrap_or(true),
            alias: request.alias.as_deref().map(parse_alias).transpose()?,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReverseShareChange {
    pub name: Option<Option<String>>,
    pub description: Option<Option<String>>,
    pub expires_at: Option<Option<Timestamp>>,
    pub max_files: Option<Option<i64>>,
    pub max_file_size_bytes: Option<Option<i64>>,
    pub max_total_bytes: Option<Option<i64>>,
    pub allowed_extensions: Option<Option<Vec<String>>>,
    pub name_field: Option<FieldPolicy>,
    pub email_field: Option<FieldPolicy>,
    pub description_field: Option<FieldPolicy>,
    pub layout: Option<ReverseShareLayout>,
    pub notify_owner: Option<bool>,
    pub is_active: Option<bool>,
    pub alias: Option<Alias>,
}

fn required<T>(
    value: Option<Option<T>>,
    field: &'static str,
) -> Result<Option<T>, ReverseShareError> {
    match value {
        Some(None) => Err(ReverseShareError::invalid(&[field])),
        other => Ok(other.flatten()),
    }
}

impl ReverseShareChange {
    pub fn parse(request: UpdateReverseShareRequest) -> Result<Self, ReverseShareError> {
        let alias = match request.alias {
            None => None,
            Some(None) => return Err(ReverseShareError::invalid(&["alias"])),
            Some(Some(raw)) => Some(parse_alias(&raw)?),
        };
        let change = Self {
            name: request.name.map(parse_name).transpose()?,
            description: request.description.map(parse_description).transpose()?,
            expires_at: request
                .expires_at
                .map(|raw| raw.as_deref().map(parse_expiry).transpose())
                .transpose()?,
            max_files: request
                .max_files
                .map(|limit| parse_limit(limit, "maxFiles"))
                .transpose()?,
            max_file_size_bytes: request.max_file_size_bytes.map(parse_size).transpose()?,
            max_total_bytes: request
                .max_total_bytes
                .map(|size| parse_bytes(size, "maxTotalBytes"))
                .transpose()?,
            allowed_extensions: request
                .allowed_extensions
                .map(parse_extensions)
                .transpose()?,
            name_field: required(request.name_field, "nameField")?,
            email_field: required(request.email_field, "emailField")?,
            description_field: required(request.description_field, "descriptionField")?,
            layout: required(request.layout, "layout")?,
            notify_owner: required(request.notify_owner, "notifyOwner")?,
            is_active: required(request.is_active, "isActive")?,
            alias,
        };
        if change == Self::default() {
            return Err(ReverseShareError::invalid(&["name", "isActive", "alias"]));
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
        mark(self.max_files.is_some(), "maxFiles");
        mark(self.max_file_size_bytes.is_some(), "maxFileSizeBytes");
        mark(self.max_total_bytes.is_some(), "maxTotalBytes");
        mark(self.allowed_extensions.is_some(), "allowedExtensions");
        mark(self.name_field.is_some(), "nameField");
        mark(self.email_field.is_some(), "emailField");
        mark(self.description_field.is_some(), "descriptionField");
        mark(self.layout.is_some(), "layout");
        mark(self.notify_owner.is_some(), "notifyOwner");
        mark(self.is_active.is_some(), "isActive");
        mark(self.alias.is_some(), "alias");
        fields
    }
}

// ---- public surface ----

/// What the public upload page shows. Never carries internal ids, the owner
/// or anything about files already received.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicReverseShare {
    pub alias: String,
    #[schema(required = true)]
    pub name: Option<String>,
    #[schema(required = true)]
    pub description: Option<String>,
    pub password_required: bool,
    /// Whether the request already holds an open upload session for this link.
    pub session_active: bool,
    pub layout: ReverseShareLayout,
    pub name_field: FieldPolicy,
    pub email_field: FieldPolicy,
    pub description_field: FieldPolicy,
    /// Largest accepted file: the lower of the link's limit and the instance limit.
    #[schema(required = true, minimum = 1)]
    pub max_file_size_bytes: Option<i64>,
    #[schema(required = true, minimum = 1)]
    pub max_files: Option<i64>,
    /// Files the link still accepts; `null` for no limit.
    #[schema(required = true, minimum = 0)]
    pub remaining_files: Option<i64>,
    /// Bytes the link accepts in total; `null` for no limit.
    #[schema(required = true, minimum = 1)]
    pub max_total_bytes: Option<i64>,
    /// Bytes the link still accepts, counting uploads in progress; `null`
    /// for no limit.
    #[schema(required = true, minimum = 0)]
    pub remaining_bytes: Option<i64>,
    #[schema(required = true)]
    pub allowed_extensions: Option<Vec<String>>,
    #[schema(required = true)]
    pub expires_at: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartUploadSessionRequest {
    /// Required when the link has a password.
    #[schema(nullable = true, max_length = 256)]
    pub password: Option<String>,
    /// Up to 100 characters; required, optional or refused by the link's `nameField`.
    #[schema(nullable = true, max_length = 100)]
    pub uploader_name: Option<String>,
    /// Governed by the link's `emailField`.
    #[schema(nullable = true, max_length = 254)]
    pub uploader_email: Option<String>,
    /// Up to 2 000 characters; governed by the link's `descriptionField`.
    #[schema(nullable = true, max_length = 2000)]
    pub description: Option<String>,
    /// The uploader's language, for example `tr-TR`. Default `en-US`.
    #[schema(nullable = true, example = "en-US")]
    pub locale: Option<String>,
}

impl JsonRequest for StartUploadSessionRequest {
    const FIELDS: &'static [JsonField] = &[
        JsonField::optional("password", JsonKind::String),
        JsonField::optional("uploaderName", JsonKind::String),
        JsonField::optional("uploaderEmail", JsonKind::String),
        JsonField::optional("description", JsonKind::String),
        JsonField::optional("locale", JsonKind::String),
    ];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UploadSessionView {
    /// When the session ends unless it is used; each upload request extends it.
    pub expires_at: String,
    #[schema(minimum = 0)]
    pub files_uploaded: i64,
    #[schema(minimum = 0)]
    pub bytes_uploaded: i64,
    pub completed: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateReverseShareTransferRequest {
    /// One to 2 000 files, each with a known `sizeBytes`. A file of an uploaded folder carries its `relativePath`; the received file keeps that folder, and nothing is created in the owner's My Files.
    #[schema(value_type = Vec<crate::features::transfers::model::TransferFileRequest>, min_items = 1, max_items = 2000)]
    pub files: Vec<Value>,
}

impl JsonRequest for CreateReverseShareTransferRequest {
    const FIELDS: &'static [JsonField] = &[JsonField::required("files", JsonKind::Array)];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_reverse_share_extensions_are_normalized() {
        assert_eq!(parse_extensions(None).unwrap(), None);
        assert_eq!(parse_extensions(Some(vec![])).unwrap(), None);
        assert_eq!(
            parse_extensions(Some(vec![".PDF".into(), "pdf".into(), " jpg ".into()])).unwrap(),
            Some(vec!["pdf".to_owned(), "jpg".to_owned()])
        );
        assert!(parse_extensions(Some(vec!["".into()])).is_err());
        assert!(parse_extensions(Some(vec!["a/b".into()])).is_err());
        assert!(parse_extensions(Some(vec!["x".into(); MAX_EXTENSIONS + 1])).is_err());
    }

    #[test]
    fn unit_reverse_share_extension_check_is_case_insensitive_on_the_final_name() {
        let list = vec!["pdf".to_owned()];
        let name = |text: &str| NameCandidate::new(text).unwrap();
        assert!(extension_allowed(Some(&list), &name("Report.PDF")));
        assert!(!extension_allowed(Some(&list), &name("Report.pdf.exe")));
        assert!(!extension_allowed(Some(&list), &name("README")));
        assert!(extension_allowed(None, &name("README")));
    }

    #[test]
    fn unit_reverse_share_state_precedence() {
        let now: Timestamp = "2026-12-10T12:00:00.000Z".parse().unwrap();
        let record = ReverseShareRecord {
            id: "0192f3a1-0000-7000-8000-000000000001".parse().unwrap(),
            owner: "0192f3a1-0000-7000-8000-000000000002".parse().unwrap(),
            public_id: "p".repeat(24),
            alias: "abc".into(),
            name: None,
            description: None,
            password_hash: None,
            is_active: true,
            suspended_reason: None,
            expires_at: None,
            max_files: None,
            max_file_size_bytes: None,
            max_total_bytes: None,
            allowed_extensions: None,
            name_field: FieldPolicy::Optional,
            email_field: FieldPolicy::Optional,
            description_field: FieldPolicy::Optional,
            layout: ReverseShareLayout::Standard,
            notify_owner: true,
            file_count: 0,
            total_bytes: 0,
            created_at: now,
            updated_at: now,
        };
        assert_eq!(record.state(now), ReverseShareState::Active);
        let expired = ReverseShareRecord {
            expires_at: Some(now),
            ..record.clone()
        };
        assert_eq!(expired.state(now), ReverseShareState::Expired);
        let inactive = ReverseShareRecord {
            is_active: false,
            ..expired
        };
        assert_eq!(inactive.state(now), ReverseShareState::Inactive);
        let suspended = ReverseShareRecord {
            suspended_reason: Some("admin_action".into()),
            ..inactive
        };
        assert_eq!(suspended.state(now), ReverseShareState::Suspended);
    }

    #[test]
    fn unit_reverse_share_change_requires_a_member() {
        let parse = |value: Value| {
            ReverseShareChange::parse(
                serde_json::from_value::<UpdateReverseShareRequest>(value).unwrap(),
            )
        };
        assert!(parse(serde_json::json!({})).is_err());
        assert!(parse(serde_json::json!({ "isActive": null })).is_err());
        assert!(parse(serde_json::json!({ "nameField": null })).is_err());
        let change = parse(serde_json::json!({ "maxFiles": null, "alias": "Inbox" })).unwrap();
        assert_eq!(change.max_files, Some(None));
        assert_eq!(change.fields(), ["maxFiles", "alias"]);
        assert_eq!(change.alias.unwrap().as_str(), "inbox");
    }

    #[test]
    fn unit_reverse_share_text_bounds() {
        assert!(parse_name(Some("a\nb".into())).is_err());
        assert!(parse_description(Some("a\nb".into())).unwrap().is_some());
        assert_eq!(parse_name(Some("  ".into())).unwrap(), None);
        assert!(check_password("abc1234", 8).is_err());
        assert!(check_password("abcd1234", 8).is_ok());
        assert!(check_password("12345678", 8).is_err());
        assert!(check_password("abcdefgh", 8).is_err());
        assert!(check_password("abcd1234", 10).is_err());
        assert!(check_password("abcde12345", 10).is_ok());
    }
}
