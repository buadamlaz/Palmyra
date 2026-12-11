use std::fmt;

use crate::domain::error_code::ErrorCode;
use crate::domain::time::InvalidTimestamp;
use crate::features::audit::error::AuditError;
use crate::features::email::error::EmailError;
use crate::features::email::link_mail::LinkMailLimit;
use crate::features::quota::error::QuotaError;
use crate::features::transfers::error::TransferError;
use crate::infra::crypto::CryptoError;
use crate::infra::db::DbError;
use crate::infra::http::error::ApiError;
use crate::infra::http::idempotency::IdempotencyError;
use crate::storage::error::StorageError;
use crate::storage::lifecycle::LifecycleError;

#[derive(Debug)]
pub enum ReverseShareError {
    /// The owner has no such link, or the public alias is unknown.
    NotFound,
    /// Turned off by its owner, suspended, being deleted, or the owner's
    /// account is deactivated. One answer for all of them.
    Inactive,
    Expired,
    AliasTaken,
    LifetimeExceeded,
    Invalid {
        fields: Vec<&'static str>,
    },
    PasswordInvalid,
    FailureBudget {
        retry_after: u64,
    },
    SessionRequired,
    FileTypeNotAllowed,
    /// The link has no room left; `limit` names the limit that was hit.
    LimitReached {
        limit: LinkLimit,
    },
    FileTooLarge {
        limit: u64,
    },
    ReceivedNotFound,
    InviteNotFound,
    MailLimited(LinkMailLimit),
    FolderNotFound,
    StorageUnavailable,
    ProviderUnsupported,
    RepositoryInvariant {
        column: &'static str,
    },
    Crypto,
    Transfer(TransferError),
    Quota(QuotaError),
    Lifecycle(LifecycleError),
    Storage(StorageError),
    Email(EmailError),
    Api(ApiError),
    Db(DbError),
    Time(InvalidTimestamp),
    Audit(AuditError),
    Idempotency(IdempotencyError),
}

/// Which of a link's ceilings refused an upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkLimit {
    /// `maxFiles`: received files plus uploads in progress.
    Files,
    /// `maxTotalBytes`: received bytes plus declared sizes in progress.
    TotalBytes,
}

impl LinkLimit {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::TotalBytes => "totalBytes",
        }
    }
}

impl ReverseShareError {
    pub fn invalid(fields: &[&'static str]) -> Self {
        Self::Invalid {
            fields: fields.to_vec(),
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::NotFound => "reverse_share_not_found",
            Self::Inactive => "reverse_share_inactive",
            Self::Expired => "reverse_share_expired",
            Self::AliasTaken => "reverse_share_alias_taken",
            Self::LifetimeExceeded => "reverse_share_lifetime_exceeded",
            Self::Invalid { .. } => "reverse_share_request_invalid",
            Self::PasswordInvalid => "reverse_share_password_invalid",
            Self::FailureBudget { .. } => "reverse_share_failure_budget",
            Self::SessionRequired => "reverse_share_session_required",
            Self::FileTypeNotAllowed => "reverse_share_file_type_not_allowed",
            Self::LimitReached { .. } => "reverse_share_limit_reached",
            Self::FileTooLarge { .. } => "reverse_share_file_too_large",
            Self::ReceivedNotFound => "received_file_not_found",
            Self::InviteNotFound => "reverse_share_invite_not_found",
            Self::MailLimited(_) => "reverse_share_mail_limited",
            Self::FolderNotFound => "reverse_share_folder_not_found",
            Self::StorageUnavailable => "reverse_share_storage_unavailable",
            Self::ProviderUnsupported => "reverse_share_provider_unsupported",
            Self::RepositoryInvariant { .. } => "reverse_share_repository_invariant",
            Self::Crypto => "reverse_share_crypto_failed",
            Self::Transfer(error) => error.kind(),
            Self::Quota(error) => error.kind(),
            Self::Lifecycle(_) => "reverse_share_lifecycle_failed",
            Self::Storage(error) => error.kind(),
            Self::Email(_) => "reverse_share_email_failed",
            Self::Api(_) => "reverse_share_upstream_failed",
            Self::Db(error) => error.kind().as_str(),
            Self::Time(_) => "reverse_share_time_out_of_range",
            Self::Audit(_) => "reverse_share_audit_failed",
            Self::Idempotency(error) => error.kind(),
        }
    }

    pub fn api_error(&self) -> ApiError {
        match self {
            Self::NotFound => ApiError::new(ErrorCode::ReverseShareNotFound),
            Self::Inactive => ApiError::new(ErrorCode::ReverseShareInactive),
            Self::Expired => ApiError::new(ErrorCode::ReverseShareExpired),
            Self::AliasTaken => ApiError::new(ErrorCode::ShareAliasTaken),
            Self::LifetimeExceeded => ApiError::validation(["expiresAt"]),
            Self::Invalid { fields } => ApiError::validation(fields.iter().copied()),
            Self::PasswordInvalid => ApiError::new(ErrorCode::SharePasswordInvalid),
            Self::FailureBudget { .. } => ApiError::new(ErrorCode::RateLimited)
                .with_detail("scope", "reverse_share.password.failures"),
            Self::SessionRequired => ApiError::new(ErrorCode::ReverseShareSessionRequired),
            Self::FileTypeNotAllowed => ApiError::new(ErrorCode::ReverseShareFileTypeNotAllowed),
            Self::LimitReached { limit } => ApiError::new(ErrorCode::ReverseShareLimitReached)
                .with_detail("limit", limit.as_str()),
            Self::FileTooLarge { limit } => ApiError::new(ErrorCode::FileTooLarge)
                .with_detail("maxSizeBytes", i64::try_from(*limit).unwrap_or(i64::MAX)),
            Self::ReceivedNotFound => ApiError::new(ErrorCode::FileNotFound),
            Self::InviteNotFound => ApiError::new(ErrorCode::NotFound),
            Self::MailLimited(limit) => {
                ApiError::new(ErrorCode::RateLimited).with_detail("scope", limit.scope)
            }
            Self::FolderNotFound => ApiError::new(ErrorCode::FolderNotFound),
            Self::StorageUnavailable | Self::ProviderUnsupported => {
                ApiError::new(ErrorCode::StorageUnavailable)
            }
            Self::Transfer(error) => error.api_error(),
            Self::Quota(error) => error.api_error(),
            Self::Storage(error) => ApiError::new(error.api_code()),
            Self::Api(error) => error.clone(),
            Self::Db(error) => ApiError::new(error.api_code()),
            Self::Idempotency(error) => ApiError::new(error.api_code()),
            Self::RepositoryInvariant { .. }
            | Self::Crypto
            | Self::Lifecycle(_)
            | Self::Email(_)
            | Self::Time(_)
            | Self::Audit(_) => ApiError::internal(),
        }
    }
}

impl fmt::Display for ReverseShareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("the reverse share does not exist"),
            Self::Inactive => f.write_str("the reverse share is not accepting uploads"),
            Self::Expired => f.write_str("the reverse share has expired"),
            Self::AliasTaken => f.write_str("the alias is already in use"),
            Self::LifetimeExceeded => {
                f.write_str("the expiry is beyond the maximum public link lifetime")
            }
            Self::Invalid { fields } => write!(f, "reverse share request is invalid: {fields:?}"),
            Self::PasswordInvalid => f.write_str("the reverse share password is wrong"),
            Self::FailureBudget { .. } => {
                f.write_str("the reverse share's password failure budget is exhausted")
            }
            Self::SessionRequired => f.write_str("no open upload session for this link"),
            Self::FileTypeNotAllowed => f.write_str("the link does not accept this file type"),
            Self::LimitReached { limit } => {
                write!(f, "the link has reached its {} limit", limit.as_str())
            }
            Self::FileTooLarge { limit } => write!(f, "the file exceeds the {limit}-byte limit"),
            Self::ReceivedNotFound => f.write_str("the received file does not exist"),
            Self::InviteNotFound => f.write_str("the address is not invited to this link"),
            Self::MailLimited(limit) => write!(f, "invitation mail refused: {limit}"),
            Self::FolderNotFound => f.write_str("the target folder does not exist"),
            Self::StorageUnavailable => f.write_str("the storage backend is unavailable"),
            Self::ProviderUnsupported => {
                f.write_str("the storage provider does not take anonymous uploads")
            }
            Self::RepositoryInvariant { column } => {
                write!(f, "a reverse share row holds an invalid value in {column}")
            }
            Self::Crypto => f.write_str("reverse share cryptography failed"),
            Self::Transfer(error) => write!(f, "reverse share transfer failed: {error}"),
            Self::Quota(error) => write!(f, "reverse share quota failed: {error}"),
            Self::Lifecycle(error) => write!(f, "reverse share storage lifecycle failed: {error}"),
            Self::Storage(error) => write!(f, "reverse share storage failed: {error}"),
            Self::Email(error) => write!(f, "reverse share notification failed: {error}"),
            Self::Api(error) => write!(f, "reverse share request failed: {error:?}"),
            Self::Db(error) => write!(f, "reverse share database operation failed: {error}"),
            Self::Time(error) => write!(f, "reverse share timestamp is out of range: {error}"),
            Self::Audit(error) => write!(f, "reverse share audit record failed: {error}"),
            Self::Idempotency(error) => write!(f, "reverse share replay record failed: {error}"),
        }
    }
}

impl std::error::Error for ReverseShareError {}

macro_rules! from_error {
    ($($source:ty => $variant:ident),* $(,)?) => {
        $(impl From<$source> for ReverseShareError {
            fn from(error: $source) -> Self {
                Self::$variant(error)
            }
        })*
    };
}

from_error!(
    DbError => Db,
    InvalidTimestamp => Time,
    AuditError => Audit,
    IdempotencyError => Idempotency,
    QuotaError => Quota,
    LifecycleError => Lifecycle,
    StorageError => Storage,
);

impl From<EmailError> for ReverseShareError {
    fn from(error: EmailError) -> Self {
        match error {
            EmailError::Database(error) => Self::Db(error),
            other => Self::Email(other),
        }
    }
}

impl From<sqlx::Error> for ReverseShareError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::from(error))
    }
}

impl From<CryptoError> for ReverseShareError {
    fn from(_: CryptoError) -> Self {
        Self::Crypto
    }
}

impl From<TransferError> for ReverseShareError {
    fn from(error: TransferError) -> Self {
        match error {
            TransferError::Db(error) => Self::Db(error),
            other => Self::Transfer(other),
        }
    }
}

impl From<ReverseShareError> for ApiError {
    fn from(error: ReverseShareError) -> Self {
        error.api_error()
    }
}
