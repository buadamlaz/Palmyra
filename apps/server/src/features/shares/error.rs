use std::fmt;

use crate::domain::error_code::ErrorCode;
use crate::domain::time::InvalidTimestamp;
use crate::features::audit::error::AuditError;
use crate::infra::crypto::CryptoError;
use crate::infra::db::DbError;
use crate::infra::http::error::ApiError;
use crate::infra::http::idempotency::IdempotencyError;

#[derive(Debug)]
pub enum ShareError {
    NotFound,
    ItemNotFound,
    FileNotFound,
    FolderNotFound,
    FolderDeleting,
    AliasTaken,
    TooManyItems,
    LifetimeExceeded,
    Invalid { fields: Vec<&'static str> },
    RepositoryInvariant { column: &'static str },
    Crypto,
    Db(DbError),
    Time(InvalidTimestamp),
    Audit(AuditError),
    Idempotency(IdempotencyError),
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
        }
    }

    pub fn api_error(&self) -> ApiError {
        match self {
            Self::NotFound => ApiError::new(ErrorCode::ShareNotFound),
            Self::ItemNotFound => ApiError::new(ErrorCode::NotFound),
            Self::FileNotFound => ApiError::new(ErrorCode::FileNotFound),
            Self::FolderNotFound => ApiError::new(ErrorCode::FolderNotFound),
            Self::FolderDeleting => ApiError::new(ErrorCode::FolderDeleting),
            Self::AliasTaken => ApiError::new(ErrorCode::ShareAliasTaken),
            Self::TooManyItems => ApiError::new(ErrorCode::BatchTooLarge),
            Self::LifetimeExceeded => ApiError::validation(["expiresAt"]),
            Self::Invalid { fields } => ApiError::validation(fields.iter().copied()),
            Self::Db(error) => ApiError::new(error.api_code()),
            Self::Idempotency(error) => ApiError::new(error.api_code()),
            Self::RepositoryInvariant { .. } | Self::Crypto | Self::Time(_) | Self::Audit(_) => {
                ApiError::internal()
            }
        }
    }
}

impl fmt::Display for ShareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("the share does not exist for this owner"),
            Self::ItemNotFound => f.write_str("the item is not part of this share"),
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

impl From<ShareError> for ApiError {
    fn from(error: ShareError) -> Self {
        error.api_error()
    }
}
