//! The administrator's audit log: a read-only, filtered and keyset-paged view
//! of `audit_events`. Nothing here writes; recording stays in `service`.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;
use utoipa::ToSchema;

use crate::domain::id::Id;
use crate::domain::time::Timestamp;
use crate::infra::crypto::hkdf::KeyRing;
use crate::infra::db::{DbError, DbPools};
use crate::infra::http::error::ApiError;
use crate::infra::http::pagination::{
    invalid_param, CursorKey, Page, PageRequest, QueryParams, SearchQuery, SortAllowlist,
    SortDirection, SortField, SortKeyKind, SortValue, TotalCount, SEARCH_PARAM, SORT_PARAM,
};

use super::listing_repo as repo;
use super::model::{AuditAction, AuditEvent};

pub const GROUP_PARAM: &str = "group";
pub const RESULT_PARAM: &str = "result";
pub const FROM_PARAM: &str = "from";
pub const TO_PARAM: &str = "to";

static AUDIT_SORT_FIELDS: [SortField; 1] = [SortField::new(
    "occurredAt",
    "e.occurred_at",
    SortKeyKind::Text,
)];
pub static AUDIT_SORT: SortAllowlist =
    SortAllowlist::new(&AUDIT_SORT_FIELDS, 0, SortDirection::Desc).with_id_column("e.id");

/// The audit log filter an event belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum AuditGroup {
    Security,
    Users,
    Files,
    Shares,
    ReceiveLinks,
    System,
}

impl AuditGroup {
    pub const ALL: [Self; 6] = [
        Self::Security,
        Self::Users,
        Self::Files,
        Self::Shares,
        Self::ReceiveLinks,
        Self::System,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Security => "security",
            Self::Users => "users",
            Self::Files => "files",
            Self::Shares => "shares",
            Self::ReceiveLinks => "receiveLinks",
            Self::System => "system",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|group| group.as_str() == raw)
    }

    /// The action codes of this group. `system` also holds any stored code
    /// this build does not know, so it is filtered as "none of the others".
    pub fn actions(self) -> Vec<&'static str> {
        AuditAction::ALL
            .iter()
            .copied()
            .filter(|action| group_of(*action) == self)
            .map(AuditAction::as_str)
            .collect()
    }

    pub fn other_actions(self) -> Vec<&'static str> {
        AuditAction::ALL
            .iter()
            .copied()
            .filter(|action| group_of(*action) != self)
            .map(AuditAction::as_str)
            .collect()
    }
}

/// The one place that sorts an action into a group. The match has no
/// wildcard, so a new action does not build until it is placed here.
pub const fn group_of(action: AuditAction) -> AuditGroup {
    match action {
        AuditAction::LoginSucceeded
        | AuditAction::LoginFailed
        | AuditAction::LoginLockedOut
        | AuditAction::Logout
        | AuditAction::PasswordChanged
        | AuditAction::PasswordResetCompleted
        | AuditAction::TwoFactorEnabled
        | AuditAction::TwoFactorDisabled
        | AuditAction::TwoFactorBackupCodesRegenerated
        | AuditAction::SessionRevoked
        | AuditAction::AllSessionsRevoked
        | AuditAction::TrustedDeviceRevoked
        | AuditAction::PasswordLoginDisabled
        | AuditAction::PasswordLoginEnabled
        | AuditAction::IdentityLinkCreated
        | AuditAction::IdentityLinkRemoved => AuditGroup::Security,
        AuditAction::UserCreated
        | AuditAction::UserRoleChanged
        | AuditAction::UserActivated
        | AuditAction::UserDeactivated
        | AuditAction::UserDeleted
        | AuditAction::UserEmailChangeRequested
        | AuditAction::UserEmailChangeConfirmed
        | AuditAction::UserPasswordResetByAdmin
        | AuditAction::QuotaOverrideChanged
        | AuditAction::InviteCreated
        | AuditAction::InviteRevoked
        | AuditAction::InviteConsumed => AuditGroup::Users,
        AuditAction::FileUploaded
        | AuditAction::FileDeleted
        | AuditAction::FolderDeleted
        | AuditAction::TransferCanceled
        | AuditAction::TransferExpired => AuditGroup::Files,
        AuditAction::ShareCreated
        | AuditAction::ShareUpdated
        | AuditAction::SharePasswordChanged
        | AuditAction::ShareItemsChanged
        | AuditAction::ShareRecipientsChanged
        | AuditAction::ShareDeleted
        | AuditAction::ShareExpiredFilesDeleted => AuditGroup::Shares,
        AuditAction::ReverseShareCreated
        | AuditAction::ReverseShareUpdated
        | AuditAction::ReverseSharePasswordChanged
        | AuditAction::ReverseShareDeleted
        | AuditAction::ReverseShareUploadCompleted
        | AuditAction::ReverseShareInvitesChanged
        | AuditAction::ReceivedFileUploaded
        | AuditAction::ReceivedFileDeleted
        | AuditAction::ReceivedFileMoved => AuditGroup::ReceiveLinks,
        AuditAction::JobDeadLettered
        | AuditAction::SettingChanged
        | AuditAction::SmtpSettingsChanged
        | AuditAction::SecurityPolicyChanged
        | AuditAction::Mandatory2faPolicyChanged
        | AuditAction::StorageOrphanDetected
        | AuditAction::QuotaDriftDetected
        | AuditAction::SetupCompleted
        | AuditAction::OperatorCliAdminRecover
        | AuditAction::OperatorCliPasswordReset
        | AuditAction::IdentityProviderCreated
        | AuditAction::IdentityProviderUpdated
        | AuditAction::IdentityProviderDeleted
        | AuditAction::IdentityProviderEnabled
        | AuditAction::IdentityProviderDisabled
        | AuditAction::BrandingLogoChanged
        | AuditAction::BrandingLogoReset
        | AuditAction::BrandingCoverChanged
        | AuditAction::BrandingCoverReset
        | AuditAction::PublicUrlChanged
        | AuditAction::BackupScheduleChanged
        | AuditAction::BackupCreated
        | AuditAction::BackupDownloaded
        | AuditAction::BackupDeleted => AuditGroup::System,
    }
}

/// The group of a stored action code; a code this build does not know is `system`.
pub fn group_of_code(code: &str) -> AuditGroup {
    AuditAction::ALL
        .iter()
        .copied()
        .find(|action| action.as_str() == code)
        .map_or(AuditGroup::System, group_of)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AuditResult {
    Success,
    Failure,
    Denied,
}

impl AuditResult {
    pub const ALL: [Self; 3] = [Self::Success, Self::Failure, Self::Denied];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
            Self::Denied => "denied",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|result| result.as_str() == raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AuditActorType {
    User,
    Anonymous,
    System,
    OperatorCli,
}

impl AuditActorType {
    pub const ALL: [Self; 4] = [Self::User, Self::Anonymous, Self::System, Self::OperatorCli];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Anonymous => "anonymous",
            Self::System => "system",
            Self::OperatorCli => "operator_cli",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == raw)
    }
}

/// A `LIKE` pattern that matches the search text anywhere, with `%`, `_`
/// and the escape character itself taken literally (`ESCAPE '\'`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainsPattern(String);

impl ContainsPattern {
    pub fn parse(query: Option<&SearchQuery>) -> Result<Option<Self>, ApiError> {
        query
            .map(|query| {
                let text = query.as_str().trim();
                if text.is_empty() {
                    return Err(invalid_param(SEARCH_PARAM));
                }
                let mut pattern = String::with_capacity(text.len() + 2);
                pattern.push('%');
                for character in text.chars() {
                    if matches!(character, '\\' | '%' | '_') {
                        pattern.push('\\');
                    }
                    pattern.push(character);
                }
                pattern.push('%');
                Ok(Self(pattern))
            })
            .transpose()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuditFilter {
    pub search: Option<ContainsPattern>,
    pub group: Option<AuditGroup>,
    pub result: Option<AuditResult>,
    pub from: Option<Timestamp>,
    pub to: Option<Timestamp>,
}

pub struct AuditListQuery {
    pub page: PageRequest,
    pub filter: AuditFilter,
}

/// Accepts any RFC 3339 instant and compares it as the canonical UTC
/// millisecond text the rows are stored in.
fn instant(params: &QueryParams, name: &'static str) -> Result<Option<Timestamp>, ApiError> {
    params
        .single(name)?
        .map(|raw| {
            time::OffsetDateTime::parse(raw, &time::format_description::well_known::Rfc3339)
                .ok()
                .and_then(|parsed| Timestamp::try_from(parsed).ok())
                .ok_or_else(|| invalid_param(name))
        })
        .transpose()
}

pub fn parse_query(raw_query: Option<&str>, keys: &KeyRing) -> Result<AuditListQuery, ApiError> {
    let params = QueryParams::parse(raw_query);
    // The log has one order, newest first; a sort is refused rather than ignored.
    if params.single(SORT_PARAM)?.is_some() {
        return Err(invalid_param(SORT_PARAM));
    }
    let group = params
        .single(GROUP_PARAM)?
        .map(|raw| AuditGroup::parse(raw).ok_or_else(|| invalid_param(GROUP_PARAM)))
        .transpose()?;
    let result = params
        .single(RESULT_PARAM)?
        .map(|raw| AuditResult::parse(raw).ok_or_else(|| invalid_param(RESULT_PARAM)))
        .transpose()?;
    let from = instant(&params, FROM_PARAM)?;
    let to = instant(&params, TO_PARAM)?;
    if from.zip(to).is_some_and(|(from, to)| from > to) {
        return Err(invalid_param(TO_PARAM));
    }
    let search =
        ContainsPattern::parse(SearchQuery::parse(params.single(SEARCH_PARAM)?)?.as_ref())?;
    let page = PageRequest::from_query(&params, &AUDIT_SORT, keys)?;
    Ok(AuditListQuery {
        page,
        filter: AuditFilter {
            search,
            group,
            result,
            from,
            to,
        },
    })
}

#[derive(Debug, Clone)]
pub struct AuditRecord {
    pub id: Id<AuditEvent>,
    pub occurred_at: Timestamp,
    pub action: String,
    pub actor_type: AuditActorType,
    pub actor_username: Option<String>,
    pub actor_role: Option<String>,
    pub actor_label: Option<String>,
    pub target_type: Option<String>,
    pub target_id: Option<String>,
    pub target_label: Option<String>,
    pub result: AuditResult,
    pub error_code: Option<String>,
    pub client_ip: Option<String>,
    pub user_agent: Option<String>,
    pub request_id: Option<String>,
    pub metadata_json: Option<String>,
}

/// One audit event as the admin audit log shows it. Secrets are never part
/// of an event: the recorders store codes, ids and labels only.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuditEventItem {
    pub id: String,
    pub occurred_at: String,
    /// The action code, such as `LOGIN_SUCCEEDED`.
    #[schema(example = "LOGIN_SUCCEEDED")]
    pub action: String,
    pub group: AuditGroup,
    pub actor_type: AuditActorType,
    /// The acting user's current username; `null` for other actors or a deleted account.
    #[schema(required = true)]
    pub actor_username: Option<String>,
    /// The acting user's current role; `null` for other actors or a deleted account.
    #[schema(required = true, example = "admin")]
    pub actor_role: Option<String>,
    /// The label recorded with the event, such as the name a failed sign-in used.
    #[schema(required = true)]
    pub actor_label: Option<String>,
    #[schema(required = true, example = "user")]
    pub target_type: Option<String>,
    #[schema(required = true)]
    pub target_id: Option<String>,
    #[schema(required = true)]
    pub target_label: Option<String>,
    pub result: AuditResult,
    #[schema(required = true, example = "AUTH_INVALID_CREDENTIALS")]
    pub error_code: Option<String>,
    #[schema(required = true)]
    pub client_ip: Option<String>,
    #[schema(required = true)]
    pub user_agent: Option<String>,
    #[schema(required = true)]
    pub request_id: Option<String>,
    /// The facts recorded with the event, each as display text (numbers and
    /// flags as their JSON text); `null` when there are none.
    #[schema(required = true)]
    pub metadata: Option<BTreeMap<String, String>>,
}

impl AuditEventItem {
    pub fn new(record: AuditRecord) -> Self {
        let metadata = record
            .metadata_json
            .as_deref()
            .and_then(|text| serde_json::from_str::<BTreeMap<String, Value>>(text).ok())
            .map(|facts| {
                facts
                    .into_iter()
                    .map(|(key, value)| match value {
                        Value::String(text) => (key, text),
                        other => (key, other.to_string()),
                    })
                    .collect()
            });
        Self {
            id: record.id.to_string(),
            occurred_at: record.occurred_at.to_string(),
            group: group_of_code(&record.action),
            action: record.action,
            actor_type: record.actor_type,
            actor_username: record.actor_username,
            actor_role: record.actor_role,
            actor_label: record.actor_label,
            target_type: record.target_type,
            target_id: record.target_id,
            target_label: record.target_label,
            result: record.result,
            error_code: record.error_code,
            client_ip: record.client_ip,
            user_agent: record.user_agent,
            request_id: record.request_id,
            metadata,
        }
    }
}

#[derive(Debug)]
pub enum AuditLogError {
    RepositoryInvariant { column: &'static str },
    Db(DbError),
}

impl AuditLogError {
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::RepositoryInvariant { .. } => "audit_log_repository_invariant",
            Self::Db(error) => error.kind().as_str(),
        }
    }

    pub fn api_error(&self) -> ApiError {
        match self {
            Self::Db(error) => ApiError::new(error.api_code()),
            Self::RepositoryInvariant { .. } => ApiError::internal(),
        }
    }
}

impl fmt::Display for AuditLogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RepositoryInvariant { column } => {
                write!(f, "the audit_events row holds an invalid value in {column}")
            }
            Self::Db(error) => write!(f, "audit log database operation failed: {error}"),
        }
    }
}

impl std::error::Error for AuditLogError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Db(error) => Some(error),
            Self::RepositoryInvariant { .. } => None,
        }
    }
}

impl From<DbError> for AuditLogError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for AuditLogError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::from(error))
    }
}

#[derive(Clone)]
pub struct AuditLogService {
    pools: DbPools,
    keys: Arc<KeyRing>,
}

impl AuditLogService {
    pub const fn new(pools: DbPools, keys: Arc<KeyRing>) -> Self {
        Self { pools, keys }
    }

    pub fn query(&self, raw_query: Option<&str>) -> Result<AuditListQuery, ApiError> {
        parse_query(raw_query, self.keys.as_ref())
    }

    /// Newest first. The total is not counted: on a busy instance that would
    /// scan the whole retention window on every page.
    pub async fn list(&self, query: AuditListQuery) -> Result<Page<AuditEventItem>, AuditLogError> {
        let records = repo::list(self.pools.reader(), &query.filter, &query.page).await?;
        let page = query.page.into_page(
            records,
            self.keys.as_ref(),
            cursor_key,
            TotalCount::Uncounted,
        );
        Ok(Page {
            items: page.items.into_iter().map(AuditEventItem::new).collect(),
            next_cursor: page.next_cursor,
            total_count: page.total_count,
        })
    }
}

fn cursor_key(record: &AuditRecord, _field: &'static SortField) -> CursorKey {
    CursorKey::new(SortValue::Text(record.occurred_at.to_string()), record.id)
}
