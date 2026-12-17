use std::fmt;

use crate::domain::error_code::ErrorCode;
use crate::domain::time::InvalidTimestamp;
use crate::features::email::error::EmailError;
use crate::features::folders::FolderError;
use crate::infra::db::DbError;
use crate::infra::http::error::ApiError;

#[derive(Debug)]
pub enum PublicShareError {
    /// Unknown, inactive, suspended, expired or exhausted share, or an owner
    /// who is no longer active: one answer for all of them.
    NotAvailable,
    GrantRequired,
    PasswordInvalid,
    FileNotFound,
    FolderNotFound,
    /// The archive would hold more entries than the configured maximum.
    ArchiveTooLarge {
        limit: u32,
    },
    FailureBudget {
        retry_after: u64,
    },
    RepositoryInvariant {
        column: &'static str,
    },
    Crypto,
    Time(InvalidTimestamp),
    Db(DbError),
    Email(EmailError),
}

impl PublicShareError {
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::NotAvailable => "public_share_not_available",
            Self::GrantRequired => "public_share_grant_required",
            Self::PasswordInvalid => "public_share_password_invalid",
            Self::FileNotFound => "public_share_file_not_found",
            Self::FolderNotFound => "public_share_folder_not_found",
            Self::ArchiveTooLarge { .. } => "public_share_archive_too_large",
            Self::FailureBudget { .. } => "public_share_failure_budget",
            Self::RepositoryInvariant { .. } => "public_share_repository_invariant",
            Self::Crypto => "public_share_crypto_failed",
            Self::Time(_) => "public_share_time_out_of_range",
            Self::Db(error) => error.kind().as_str(),
            Self::Email(_) => "public_share_email_failed",
        }
    }

    pub fn api_error(&self) -> ApiError {
        match self {
            Self::NotAvailable => ApiError::new(ErrorCode::ShareNotAvailable),
            Self::GrantRequired => ApiError::new(ErrorCode::ShareGrantRequired),
            Self::PasswordInvalid => ApiError::new(ErrorCode::SharePasswordInvalid),
            Self::FileNotFound => ApiError::new(ErrorCode::FileNotFound),
            Self::FolderNotFound => ApiError::new(ErrorCode::FolderNotFound),
            Self::ArchiveTooLarge { limit } => ApiError::new(ErrorCode::ArchiveTooLarge)
                .with_detail("maxEntries", i64::from(*limit)),
            Self::FailureBudget { .. } => ApiError::new(ErrorCode::RateLimited)
                .with_detail("scope", "share.password.failures"),
            Self::Db(error) => ApiError::new(error.api_code()),
            Self::RepositoryInvariant { .. } | Self::Crypto | Self::Time(_) | Self::Email(_) => {
                ApiError::internal()
            }
        }
    }
}

impl fmt::Display for PublicShareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAvailable => f.write_str("the share link is not available"),
            Self::GrantRequired => f.write_str("no valid grant for this share was presented"),
            Self::PasswordInvalid => f.write_str("the share password did not verify"),
            Self::FileNotFound => f.write_str("the file is not reachable from this share"),
            Self::FolderNotFound => f.write_str("the folder is not reachable from this share"),
            Self::ArchiveTooLarge { limit } => {
                write!(f, "the archive would hold more than {limit} entries")
            }
            Self::FailureBudget { .. } => {
                f.write_str("the share's password failure budget is exhausted")
            }
            Self::RepositoryInvariant { column } => {
                write!(f, "a share row holds an invalid value in {column}")
            }
            Self::Crypto => f.write_str("share grant cryptography failed"),
            Self::Time(error) => write!(f, "share timestamp is out of range: {error}"),
            Self::Db(error) => write!(f, "public share database operation failed: {error}"),
            Self::Email(error) => write!(f, "download notification could not be queued: {error}"),
        }
    }
}

impl std::error::Error for PublicShareError {}

impl From<DbError> for PublicShareError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<EmailError> for PublicShareError {
    fn from(error: EmailError) -> Self {
        match error {
            EmailError::Database(error) => Self::Db(error),
            other => Self::Email(other),
        }
    }
}

impl From<sqlx::Error> for PublicShareError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::from(error))
    }
}

impl From<FolderError> for PublicShareError {
    fn from(error: FolderError) -> Self {
        match error {
            FolderError::Db(error) => Self::Db(error),
            _ => Self::RepositoryInvariant {
                column: "folder_totals",
            },
        }
    }
}

impl From<InvalidTimestamp> for PublicShareError {
    fn from(error: InvalidTimestamp) -> Self {
        Self::Time(error)
    }
}
