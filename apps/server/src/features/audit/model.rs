use crate::domain::time::Timestamp;
use crate::infra::http::proxy::ResolvedClient;
use crate::infra::http::request_id::RequestId;
use crate::infra::jobs::runtime::FailureClass;
use crate::infra::ratelimit::key::limit_address;

use super::actions::{ActionSpec, Metadata};

pub const MAX_ACTOR_ID: usize = 64;
pub const MAX_ACTOR_LABEL: usize = 320;
pub const MAX_TARGET_ID: usize = 128;
pub const MAX_TARGET_LABEL: usize = 320;
pub const MAX_REQUEST_ID: usize = 64;
pub const MAX_USER_AGENT: usize = 256;

fn bounded(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActorType {
    User,
    Anonymous,
    System,
    OperatorCli,
}

impl ActorType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Anonymous => "anonymous",
            Self::System => "system",
            Self::OperatorCli => "operator_cli",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    kind: ActorType,
    user_id: Option<String>,
    label: Option<String>,
}

impl Actor {
    pub fn user(user_id: &str, label: &str) -> Self {
        Self {
            kind: ActorType::User,
            user_id: Some(bounded(user_id, MAX_ACTOR_ID)),
            label: Some(bounded(label, MAX_ACTOR_LABEL)),
        }
    }

    pub fn anonymous(label: &str) -> Self {
        Self {
            kind: ActorType::Anonymous,
            user_id: None,
            label: Some(bounded(label, MAX_ACTOR_LABEL)),
        }
    }

    pub const fn system() -> Self {
        Self {
            kind: ActorType::System,
            user_id: None,
            label: None,
        }
    }

    pub fn operator_cli(label: &str) -> Self {
        Self {
            kind: ActorType::OperatorCli,
            user_id: None,
            label: Some(bounded(label, MAX_ACTOR_LABEL)),
        }
    }

    pub const fn kind(&self) -> ActorType {
        self.kind
    }

    pub fn user_id(&self) -> Option<&str> {
        self.user_id.as_deref()
    }

    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetType {
    User,
    File,
    Folder,
    Share,
    ReverseShare,
    ReceivedFile,
    Setting,
    Provider,
    IdentityLink,
    Session,
    TrustedDevice,
    Invite,
    Job,
    BrandingAsset,
    TusUpload,
    S3MultipartUpload,
    System,
}

impl TargetType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::File => "file",
            Self::Folder => "folder",
            Self::Share => "share",
            Self::ReverseShare => "reverse_share",
            Self::ReceivedFile => "received_file",
            Self::Setting => "setting",
            Self::Provider => "provider",
            Self::IdentityLink => "identity_link",
            Self::Session => "session",
            Self::TrustedDevice => "trusted_device",
            Self::Invite => "invite",
            Self::Job => "job",
            Self::BrandingAsset => "branding_asset",
            Self::TusUpload => "tus_upload",
            Self::S3MultipartUpload => "s3_multipart_upload",
            Self::System => "system",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    kind: TargetType,
    id: Option<String>,
    label: Option<String>,
}

impl Target {
    pub const fn new(kind: TargetType) -> Self {
        Self {
            kind,
            id: None,
            label: None,
        }
    }

    #[must_use]
    pub fn id(mut self, id: &str) -> Self {
        self.id = Some(bounded(id, MAX_TARGET_ID));
        self
    }

    #[must_use]
    pub fn label(mut self, label: &str) -> Self {
        self.label = Some(bounded(label, MAX_TARGET_LABEL));
        self
    }

    pub const fn kind(&self) -> TargetType {
        self.kind
    }

    pub fn id_value(&self) -> Option<&str> {
        self.id.as_deref()
    }

    pub fn label_value(&self) -> Option<&str> {
        self.label.as_deref()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditCode {
    HandlerFailed,
    HandlerRejected,
    HandlerPanicked,
    NoHandler,
    AuthInvalidCredentials,
    AuthLocked,
    AuthAccountInactive,
    Auth2faInvalid,
}

impl AuditCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::HandlerFailed => "JOB_HANDLER_FAILED",
            Self::HandlerRejected => "JOB_HANDLER_REJECTED",
            Self::HandlerPanicked => "JOB_HANDLER_PANICKED",
            Self::NoHandler => "JOB_NO_HANDLER",
            Self::AuthInvalidCredentials => "AUTH_INVALID_CREDENTIALS",
            Self::AuthLocked => "AUTH_LOCKED",
            Self::AuthAccountInactive => "AUTH_ACCOUNT_INACTIVE",
            Self::Auth2faInvalid => "AUTH_2FA_INVALID",
        }
    }
}

impl From<FailureClass> for AuditCode {
    fn from(failure: FailureClass) -> Self {
        match failure {
            FailureClass::HandlerFailed => Self::HandlerFailed,
            FailureClass::HandlerRejected => Self::HandlerRejected,
            FailureClass::HandlerPanicked => Self::HandlerPanicked,
            FailureClass::NoHandler => Self::NoHandler,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Success,
    Failure(AuditCode),
    Denied(AuditCode),
}

impl Outcome {
    pub const fn result_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure(_) => "failure",
            Self::Denied(_) => "denied",
        }
    }

    pub const fn error_code(self) -> Option<&'static str> {
        match self {
            Self::Success => None,
            Self::Failure(code) | Self::Denied(code) => Some(code.as_str()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WritePath {
    InTransaction,
    Enqueued,
}

impl WritePath {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InTransaction => "in_transaction",
            Self::Enqueued => "enqueued",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditAction {
    JobDeadLettered,
    SettingChanged,
    SmtpSettingsChanged,
    SecurityPolicyChanged,
    Mandatory2faPolicyChanged,
    StorageOrphanDetected,
    QuotaDriftDetected,
    SessionRevoked,
    AllSessionsRevoked,
    TrustedDeviceRevoked,
    SetupCompleted,
    UserCreated,
    UserRoleChanged,
    UserActivated,
    UserDeactivated,
    UserDeleted,
    UserEmailChangeRequested,
    UserEmailChangeConfirmed,
    UserPasswordResetByAdmin,
    QuotaOverrideChanged,
    InviteCreated,
    InviteRevoked,
    InviteConsumed,
    LoginSucceeded,
    LoginFailed,
    LoginLockedOut,
    Logout,
    PasswordChanged,
    PasswordResetCompleted,
    TwoFactorEnabled,
    TwoFactorDisabled,
    TwoFactorBackupCodesRegenerated,
    OperatorCliAdminRecover,
    OperatorCliPasswordReset,
    IdentityProviderCreated,
    IdentityProviderUpdated,
    IdentityProviderDeleted,
    IdentityProviderEnabled,
    IdentityProviderDisabled,
    IdentityLinkCreated,
    IdentityLinkRemoved,
    PasswordLoginDisabled,
    PasswordLoginEnabled,
    FileUploaded,
    FileDeleted,
    FolderDeleted,
    TransferCanceled,
    TransferExpired,
    ShareCreated,
    ShareUpdated,
    SharePasswordChanged,
    ShareItemsChanged,
    ShareRecipientsChanged,
    ShareDeleted,
    ShareExpiredFilesDeleted,
    ReverseShareCreated,
    ReverseShareUpdated,
    ReverseSharePasswordChanged,
    ReverseShareDeleted,
    ReverseShareUploadCompleted,
    ReverseShareInvitesChanged,
    ReceivedFileUploaded,
    ReceivedFileDeleted,
    ReceivedFileMoved,
    BrandingLogoChanged,
    BrandingLogoReset,
    BrandingCoverChanged,
    BrandingCoverReset,
    PublicUrlChanged,
    BackupScheduleChanged,
    BackupCreated,
    BackupDownloaded,
    BackupDeleted,
}

impl AuditAction {
    pub const ALL: &'static [Self] = &[
        Self::JobDeadLettered,
        Self::SettingChanged,
        Self::SmtpSettingsChanged,
        Self::SecurityPolicyChanged,
        Self::Mandatory2faPolicyChanged,
        Self::StorageOrphanDetected,
        Self::QuotaDriftDetected,
        Self::SessionRevoked,
        Self::AllSessionsRevoked,
        Self::TrustedDeviceRevoked,
        Self::SetupCompleted,
        Self::UserCreated,
        Self::UserRoleChanged,
        Self::UserActivated,
        Self::UserDeactivated,
        Self::UserDeleted,
        Self::UserEmailChangeRequested,
        Self::UserEmailChangeConfirmed,
        Self::UserPasswordResetByAdmin,
        Self::QuotaOverrideChanged,
        Self::InviteCreated,
        Self::InviteRevoked,
        Self::InviteConsumed,
        Self::LoginSucceeded,
        Self::LoginFailed,
        Self::LoginLockedOut,
        Self::Logout,
        Self::PasswordChanged,
        Self::PasswordResetCompleted,
        Self::TwoFactorEnabled,
        Self::TwoFactorDisabled,
        Self::TwoFactorBackupCodesRegenerated,
        Self::OperatorCliAdminRecover,
        Self::OperatorCliPasswordReset,
        Self::IdentityProviderCreated,
        Self::IdentityProviderUpdated,
        Self::IdentityProviderDeleted,
        Self::IdentityProviderEnabled,
        Self::IdentityProviderDisabled,
        Self::IdentityLinkCreated,
        Self::IdentityLinkRemoved,
        Self::PasswordLoginDisabled,
        Self::PasswordLoginEnabled,
        Self::FileUploaded,
        Self::FileDeleted,
        Self::FolderDeleted,
        Self::TransferCanceled,
        Self::TransferExpired,
        Self::ShareCreated,
        Self::ShareUpdated,
        Self::SharePasswordChanged,
        Self::ShareItemsChanged,
        Self::ShareRecipientsChanged,
        Self::ShareDeleted,
        Self::ShareExpiredFilesDeleted,
        Self::ReverseShareCreated,
        Self::ReverseShareUpdated,
        Self::ReverseSharePasswordChanged,
        Self::ReverseShareDeleted,
        Self::ReverseShareUploadCompleted,
        Self::ReverseShareInvitesChanged,
        Self::ReceivedFileUploaded,
        Self::ReceivedFileDeleted,
        Self::ReceivedFileMoved,
        Self::BrandingLogoChanged,
        Self::BrandingLogoReset,
        Self::BrandingCoverChanged,
        Self::BrandingCoverReset,
        Self::PublicUrlChanged,
        Self::BackupScheduleChanged,
        Self::BackupCreated,
        Self::BackupDownloaded,
        Self::BackupDeleted,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::JobDeadLettered => "JOB_DEAD_LETTERED",
            Self::SettingChanged => "SETTING_CHANGED",
            Self::SmtpSettingsChanged => "SMTP_SETTINGS_CHANGED",
            Self::SecurityPolicyChanged => "SECURITY_POLICY_CHANGED",
            Self::Mandatory2faPolicyChanged => "MANDATORY_2FA_POLICY_CHANGED",
            Self::StorageOrphanDetected => "STORAGE_ORPHAN_DETECTED",
            Self::QuotaDriftDetected => "QUOTA_DRIFT_DETECTED",
            Self::SessionRevoked => "SESSION_REVOKED",
            Self::AllSessionsRevoked => "ALL_SESSIONS_REVOKED",
            Self::TrustedDeviceRevoked => "TRUSTED_DEVICE_REVOKED",
            Self::SetupCompleted => "SETUP_COMPLETED",
            Self::UserCreated => "USER_CREATED",
            Self::UserRoleChanged => "USER_ROLE_CHANGED",
            Self::UserActivated => "USER_ACTIVATED",
            Self::UserDeactivated => "USER_DEACTIVATED",
            Self::UserDeleted => "USER_DELETED",
            Self::UserEmailChangeRequested => "USER_EMAIL_CHANGE_REQUESTED",
            Self::UserEmailChangeConfirmed => "USER_EMAIL_CHANGE_CONFIRMED",
            Self::UserPasswordResetByAdmin => "USER_PASSWORD_RESET_BY_ADMIN",
            Self::QuotaOverrideChanged => "QUOTA_OVERRIDE_CHANGED",
            Self::InviteCreated => "INVITE_CREATED",
            Self::InviteRevoked => "INVITE_REVOKED",
            Self::InviteConsumed => "INVITE_CONSUMED",
            Self::LoginSucceeded => "LOGIN_SUCCEEDED",
            Self::LoginFailed => "LOGIN_FAILED",
            Self::LoginLockedOut => "LOGIN_LOCKED_OUT",
            Self::Logout => "LOGOUT",
            Self::PasswordChanged => "PASSWORD_CHANGED",
            Self::PasswordResetCompleted => "PASSWORD_RESET_COMPLETED",
            Self::TwoFactorEnabled => "TWO_FACTOR_ENABLED",
            Self::TwoFactorDisabled => "TWO_FACTOR_DISABLED",
            Self::TwoFactorBackupCodesRegenerated => "TWO_FACTOR_BACKUP_CODES_REGENERATED",
            Self::OperatorCliAdminRecover => "OPERATOR_CLI_ADMIN_RECOVER",
            Self::OperatorCliPasswordReset => "OPERATOR_CLI_PASSWORD_RESET",
            Self::IdentityProviderCreated => "IDENTITY_PROVIDER_CREATED",
            Self::IdentityProviderUpdated => "IDENTITY_PROVIDER_UPDATED",
            Self::IdentityProviderDeleted => "IDENTITY_PROVIDER_DELETED",
            Self::IdentityProviderEnabled => "IDENTITY_PROVIDER_ENABLED",
            Self::IdentityProviderDisabled => "IDENTITY_PROVIDER_DISABLED",
            Self::IdentityLinkCreated => "IDENTITY_LINK_CREATED",
            Self::IdentityLinkRemoved => "IDENTITY_LINK_REMOVED",
            Self::PasswordLoginDisabled => "PASSWORD_LOGIN_DISABLED",
            Self::PasswordLoginEnabled => "PASSWORD_LOGIN_ENABLED",
            Self::FileUploaded => "FILE_UPLOADED",
            Self::FileDeleted => "FILE_DELETED",
            Self::FolderDeleted => "FOLDER_DELETED",
            Self::TransferCanceled => "TRANSFER_CANCELED",
            Self::TransferExpired => "TRANSFER_EXPIRED",
            Self::ShareCreated => "SHARE_CREATED",
            Self::ShareUpdated => "SHARE_UPDATED",
            Self::SharePasswordChanged => "SHARE_PASSWORD_CHANGED",
            Self::ShareItemsChanged => "SHARE_ITEMS_CHANGED",
            Self::ShareRecipientsChanged => "SHARE_RECIPIENTS_CHANGED",
            Self::ShareDeleted => "SHARE_DELETED",
            Self::ShareExpiredFilesDeleted => "SHARE_EXPIRED_FILES_DELETED",
            Self::ReverseShareCreated => "REVERSE_SHARE_CREATED",
            Self::ReverseShareUpdated => "REVERSE_SHARE_UPDATED",
            Self::ReverseSharePasswordChanged => "REVERSE_SHARE_PASSWORD_CHANGED",
            Self::ReverseShareDeleted => "REVERSE_SHARE_DELETED",
            Self::ReverseShareUploadCompleted => "REVERSE_SHARE_UPLOAD_COMPLETED",
            Self::ReverseShareInvitesChanged => "REVERSE_SHARE_INVITES_CHANGED",
            Self::ReceivedFileUploaded => "RECEIVED_FILE_UPLOADED",
            Self::ReceivedFileDeleted => "RECEIVED_FILE_DELETED",
            Self::ReceivedFileMoved => "RECEIVED_FILE_MOVED",
            Self::BrandingLogoChanged => "BRANDING_LOGO_CHANGED",
            Self::BrandingLogoReset => "BRANDING_LOGO_RESET",
            Self::BrandingCoverChanged => "BRANDING_COVER_CHANGED",
            Self::BrandingCoverReset => "BRANDING_COVER_RESET",
            Self::PublicUrlChanged => "PUBLIC_URL_CHANGED",
            Self::BackupScheduleChanged => "BACKUP_SCHEDULE_CHANGED",
            Self::BackupCreated => "BACKUP_CREATED",
            Self::BackupDownloaded => "BACKUP_DOWNLOADED",
            Self::BackupDeleted => "BACKUP_DELETED",
        }
    }

    pub const fn write_path(self) -> WritePath {
        match self {
            Self::JobDeadLettered
            | Self::StorageOrphanDetected
            | Self::QuotaDriftDetected
            | Self::LoginSucceeded
            | Self::LoginFailed
            | Self::LoginLockedOut
            | Self::Logout
            | Self::TransferExpired
            | Self::BackupCreated
            | Self::BackupDownloaded
            | Self::BackupDeleted => WritePath::Enqueued,
            Self::SettingChanged
            | Self::SmtpSettingsChanged
            | Self::SecurityPolicyChanged
            | Self::Mandatory2faPolicyChanged
            | Self::SessionRevoked
            | Self::AllSessionsRevoked
            | Self::TrustedDeviceRevoked
            | Self::SetupCompleted
            | Self::UserCreated
            | Self::UserRoleChanged
            | Self::UserActivated
            | Self::UserDeactivated
            | Self::UserDeleted
            | Self::UserEmailChangeRequested
            | Self::UserEmailChangeConfirmed
            | Self::UserPasswordResetByAdmin
            | Self::QuotaOverrideChanged
            | Self::InviteCreated
            | Self::InviteRevoked
            | Self::InviteConsumed
            | Self::PasswordChanged
            | Self::PasswordResetCompleted
            | Self::TwoFactorEnabled
            | Self::TwoFactorDisabled
            | Self::TwoFactorBackupCodesRegenerated
            | Self::OperatorCliAdminRecover
            | Self::OperatorCliPasswordReset
            | Self::IdentityProviderCreated
            | Self::IdentityProviderUpdated
            | Self::IdentityProviderDeleted
            | Self::IdentityProviderEnabled
            | Self::IdentityProviderDisabled
            | Self::IdentityLinkCreated
            | Self::IdentityLinkRemoved
            | Self::PasswordLoginDisabled
            | Self::PasswordLoginEnabled
            | Self::FileUploaded
            | Self::FileDeleted
            | Self::FolderDeleted
            | Self::TransferCanceled
            | Self::ShareCreated
            | Self::ShareUpdated
            | Self::SharePasswordChanged
            | Self::ShareItemsChanged
            | Self::ShareRecipientsChanged
            | Self::ShareDeleted
            | Self::ShareExpiredFilesDeleted
            | Self::ReverseShareCreated
            | Self::ReverseShareUpdated
            | Self::ReverseSharePasswordChanged
            | Self::ReverseShareDeleted
            | Self::ReverseShareUploadCompleted
            | Self::ReverseShareInvitesChanged
            | Self::ReceivedFileUploaded
            | Self::ReceivedFileDeleted
            | Self::ReceivedFileMoved
            | Self::BrandingLogoChanged
            | Self::BrandingLogoReset
            | Self::BrandingCoverChanged
            | Self::BrandingCoverReset
            | Self::PublicUrlChanged
            | Self::BackupScheduleChanged => WritePath::InTransaction,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientMetadata {
    request_id: Option<String>,
    client_ip: Option<String>,
    user_agent: Option<String>,
}

impl ClientMetadata {
    pub const fn none() -> Self {
        Self {
            request_id: None,
            client_ip: None,
            user_agent: None,
        }
    }

    pub fn request_only(request_id: &str) -> Self {
        Self {
            request_id: Some(bounded(request_id, MAX_REQUEST_ID)),
            client_ip: None,
            user_agent: None,
        }
    }

    pub fn from_request(
        client: &ResolvedClient,
        request_id: Option<&RequestId>,
        user_agent: Option<&str>,
    ) -> Self {
        Self {
            request_id: request_id.map(|id| bounded(id.as_str(), MAX_REQUEST_ID)),
            client_ip: Some(client.ip().to_string()),
            user_agent: user_agent.map(|agent| bounded(agent, MAX_USER_AGENT)),
        }
    }

    pub fn request_id(&self) -> Option<&str> {
        self.request_id.as_deref()
    }

    pub fn client_ip(&self) -> Option<&str> {
        self.client_ip.as_deref()
    }

    /// The address a failure budget counts against: an IPv6 client by its
    /// /64, like every rate limit (see `limit_address`).
    pub fn limit_ip(&self) -> Option<String> {
        self.client_ip.as_deref().map(|text| {
            text.parse::<std::net::IpAddr>()
                .map_or_else(|_| text.to_owned(), |ip| limit_address(ip).to_string())
        })
    }

    pub fn user_agent(&self) -> Option<&str> {
        self.user_agent.as_deref()
    }
}

#[derive(Debug, Clone)]
pub struct AuditEvent {
    spec: ActionSpec,
    actor: Actor,
    target: Option<Target>,
    outcome: Outcome,
    occurred_at: Timestamp,
    client: ClientMetadata,
}

impl AuditEvent {
    pub fn new(spec: ActionSpec, actor: Actor, outcome: Outcome, occurred_at: Timestamp) -> Self {
        Self {
            spec,
            actor,
            target: None,
            outcome,
            occurred_at,
            client: ClientMetadata::none(),
        }
    }

    #[must_use]
    pub fn with_target(mut self, target: Target) -> Self {
        self.target = Some(target);
        self
    }

    #[must_use]
    pub fn with_client(mut self, client: ClientMetadata) -> Self {
        self.client = client;
        self
    }

    pub fn action(&self) -> AuditAction {
        self.spec.action()
    }

    pub fn metadata(&self) -> &Metadata {
        self.spec.metadata()
    }

    pub const fn actor(&self) -> &Actor {
        &self.actor
    }

    pub const fn target(&self) -> Option<&Target> {
        self.target.as_ref()
    }

    pub const fn outcome(&self) -> Outcome {
        self.outcome
    }

    pub const fn occurred_at(&self) -> Timestamp {
        self.occurred_at
    }

    pub const fn client(&self) -> &ClientMetadata {
        &self.client
    }
}
