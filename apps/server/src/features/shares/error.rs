use std::fmt;

use crate::domain::error_code::ErrorCode;
use crate::domain::time::InvalidTimestamp;
use crate::features::audit::error::AuditError;
use crate::features::email::error::EmailError;
use crate::features::email::link_mail::LinkMailLimit;
use crate::features::files::delete::DeleteError;
use crate::features::folders::FolderError;
use crate::infra::crypto::CryptoError;
use crate::infra::db::DbError;
use crate::infra::http::error::ApiError;
use crate::infra::http::idempotency::IdempotencyError;

use super::model::ShareState;

#[derive(Debug)]
pub enum ShareError {
    NotFound,
    ItemNotFound,
    RecipientNotFound,
    /// The link cannot be mailed in its current state.
    NotAvailable {
        state: ShareState,
    },
    MailLimited(LinkMailLimit),
    /// The administrator turned link mails off.
    MailDisabled,
    FileNotFound,
    FolderNotFound,
    FolderDeleting,
    AliasTaken,
    TooManyItems,
    LifetimeExceeded,
    Invalid {
        fields: Vec<&'static str>,
    },
    RepositoryInvariant {
        column: &'static str,
    },
    Crypto,
    Db(DbError),
    Time(InvalidTimestamp),
    Audit(AuditError),
    Idempotency(IdempotencyError),
    Email(EmailError),
}

impl ShareError {
    pub fn invalid(fields: &[&'static str]) -> Self {
        Self::Invalid {
            fields: fields.to_vec(),
        }
    }

    pub const fn kind(&self) -> &'static str {
        match self {
            Self::NotFound => "share_not_found",
            Self::ItemNotFound => "share_item_not_found",
            Self::RecipientNotFound => "share_recipient_not_found",
            Self::NotAvailable { .. } => "share_not_available",
            Self::MailLimited(_) => "share_mail_limited",
            Self::MailDisabled => "share_mail_disabled",
            Self::FileNotFound => "share_file_not_found",
            Self::FolderNotFound => "share_folder_not_found",
            Self::FolderDeleting => "share_folder_deleting",
            Self::AliasTaken => "share_alias_taken",
            Self::TooManyItems => "share_too_many_items",
            Self::LifetimeExceeded => "share_lifetime_exceeded",
            Self::Invalid { .. } => "share_request_invalid",
            Self::RepositoryInvariant { .. } => "share_repository_invariant",
            Self::Crypto => "share_crypto_failed",
            Self::Db(error) => error.kind().as_str(),
            Self::Time(_) => "share_time_out_of_range",
            Self::Audit(_) => "share_audit_failed",
            Self::Idempotency(error) => error.kind(),
            Self::Email(_) => "share_email_failed",
        }
    }

    /// Seconds a refused mail should wait, for the `Retry-After` header.
    pub const fn retry_after(&self) -> Option<u64> {
        match self {
            Self::MailLimited(limit) => Some(limit.retry_after),
            _ => None,
        }
    }

    pub fn api_error(&self) -> ApiError {
        match self {
            Self::NotFound => ApiError::new(ErrorCode::ShareNotFound),
            Self::ItemNotFound | Self::RecipientNotFound => ApiError::new(ErrorCode::NotFound),
            Self::NotAvailable { state } => {
                ApiError::new(ErrorCode::ShareNotAvailable).with_detail("state", state.as_str())
            }
            Self::MailLimited(limit) => {
                ApiError::new(ErrorCode::RateLimited).with_detail("scope", limit.scope)
            }
            Self::MailDisabled => ApiError::new(ErrorCode::LinkMailDisabled),
            Self::FileNotFound => ApiError::new(ErrorCode::FileNotFound),
            Self::FolderNotFound => ApiError::new(ErrorCode::FolderNotFound),
            Self::FolderDeleting => ApiError::new(ErrorCode::FolderDeleting),
            Self::AliasTaken => ApiError::new(ErrorCode::ShareAliasTaken),
            Self::TooManyItems => ApiError::new(ErrorCode::BatchTooLarge),
            Self::LifetimeExceeded => ApiError::validation(["expiresAt"]),
            Self::Invalid { fields } => ApiError::validation(fields.iter().copied()),
            Self::Db(error) => ApiError::new(error.api_code()),
            Self::Idempotency(error) => ApiError::new(error.api_code()),
            Self::RepositoryInvariant { .. }
            | Self::Crypto
            | Self::Time(_)
            | Self::Audit(_)
            | Self::Email(_) => ApiError::internal(),
        }
    }
}

impl fmt::Display for ShareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("the share does not exist for this owner"),
            Self::ItemNotFound => f.write_str("the item is not part of this share"),
            Self::RecipientNotFound => f.write_str("the address is not a recipient of this share"),
            Self::NotAvailable { state } => {
                write!(f, "the share is {} and cannot be mailed", state.as_str())
            }
            Self::MailLimited(limit) => write!(f, "share mail refused: {limit}"),
            Self::MailDisabled => f.write_str("link mails are turned off on this instance"),
            Self::FileNotFound => f.write_str("a selected file does not exist for this owner"),
            Self::FolderNotFound => f.write_str("a selected folder does not exist for this owner"),
            Self::FolderDeleting => f.write_str("a selected item is being deleted"),
            Self::AliasTaken => f.write_str("the alias is already in use"),
            Self::TooManyItems => f.write_str("the share would hold too many items"),
            Self::LifetimeExceeded => {
                f.write_str("the expiry is beyond the maximum public link lifetime")
            }
            Self::Invalid { fields } => write!(f, "share request is invalid: {fields:?}"),
            Self::RepositoryInvariant { column } => {
                write!(f, "the shares row holds an invalid value in {column}")
            }
            Self::Crypto => f.write_str("share password hashing failed"),
            Self::Db(error) => write!(f, "share database operation failed: {error}"),
            Self::Time(error) => write!(f, "share timestamp is out of range: {error}"),
            Self::Audit(error) => write!(f, "share audit record failed: {error}"),
            Self::Idempotency(error) => write!(f, "share replay record failed: {error}"),
            Self::Email(error) => write!(f, "share mail could not be queued: {error}"),
        }
    }
}

impl std::error::Error for ShareError {}

impl From<DbError> for ShareError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for ShareError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::from(error))
    }
}

impl From<InvalidTimestamp> for ShareError {
    fn from(error: InvalidTimestamp) -> Self {
        Self::Time(error)
    }
}

impl From<AuditError> for ShareError {
    fn from(error: AuditError) -> Self {
        Self::Audit(error)
    }
}

impl From<CryptoError> for ShareError {
    fn from(_: CryptoError) -> Self {
        Self::Crypto
    }
}

impl From<IdempotencyError> for ShareError {
    fn from(error: IdempotencyError) -> Self {
        Self::Idempotency(error)
    }
}

impl From<EmailError> for ShareError {
    fn from(error: EmailError) -> Self {
        match error {
            EmailError::Database(error) => Self::Db(error),
            other => Self::Email(other),
        }
    }
}

impl From<DeleteError> for ShareError {
    fn from(error: DeleteError) -> Self {
        match error {
            DeleteError::Db(error) => Self::Db(error),
            DeleteError::Time(error) => Self::Time(error),
            DeleteError::Audit(error) => Self::Audit(error),
            _ => Self::RepositoryInvariant {
                column: "expired_files",
            },
        }
    }
}

impl From<FolderError> for ShareError {
    fn from(error: FolderError) -> Self {
        match error {
            FolderError::Db(error) => Self::Db(error),
            _ => Self::RepositoryInvariant {
                column: "expired_folders",
            },
        }
    }
}

impl From<ShareError> for ApiError {
    fn from(error: ShareError) -> Self {
        error.api_error()
    }
}
