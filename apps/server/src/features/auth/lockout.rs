use sqlx::sqlite::SqliteRow;
use sqlx::Row;
use time::Duration;

use crate::domain::clock::Clock;
use crate::domain::id::Id;
use crate::domain::time::Timestamp;
use crate::features::settings::model::AppSettings;
use crate::features::users::model::{NormalizedIdentifier, UserId};
use crate::infra::db::WriteTx;

use super::error::LoginError;

pub enum LoginAttemptRow {}
pub type LoginAttemptId = Id<LoginAttemptRow>;

const MAX_IP_CHARS: usize = 45;
const MAX_USER_AGENT_CHARS: usize = 512;
const MAX_REQUEST_ID_CHARS: usize = 64;

const INSERT_ATTEMPT: &str = "INSERT INTO login_attempts (
        id, at, identifier_normalized, user_id, method, result, ip, user_agent, request_id
    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)";

/// Failed password attempts against one identifier since its last success,
/// from any address. Drives the account-wide slowdown.
const RECENT_FAILURES: &str = "SELECT COUNT(*) FROM login_attempts
    WHERE identifier_normalized = ?1
      AND at > ?2
      AND at > COALESCE((SELECT MAX(at) FROM login_attempts
                         WHERE identifier_normalized = ?1 AND result = 'success'), '')
      AND result IN ('bad_credentials', 'unknown_identifier', 'locked_out', 'totp_failed')";

/// Failures tolerated before the slowdown starts, the window they are
/// counted in, and the longest pause.
const SLOWDOWN_FREE_FAILURES: i64 = 5;
const SLOWDOWN_WINDOW: Duration = Duration::minutes(15);
const SLOWDOWN_MAX_SECONDS: i64 = 5;

/// The pause before checking a password for an identifier that keeps failing
/// from many addresses: one more second per failure past the free ones, at
/// most five. It never refuses, so a stranger can slow an account down but
/// never lock its owner out; it is counted per identifier, known or not, so
/// it does not tell whether an account exists.
pub fn slowdown_for(failures: i64) -> std::time::Duration {
    let seconds = (failures - SLOWDOWN_FREE_FAILURES + 1).clamp(0, SLOWDOWN_MAX_SECONDS);
    std::time::Duration::from_secs(seconds.unsigned_abs())
}

pub async fn recent_failures(
    reader: &crate::infra::db::ReadPool,
    clock: &dyn Clock,
    identifier: &NormalizedIdentifier,
) -> Result<i64, LoginError> {
    let since = Timestamp::try_from(clock.now() - SLOWDOWN_WINDOW)?;
    let count: i64 = sqlx::query_scalar(RECENT_FAILURES)
        .bind(identifier.as_str())
        .bind(since.to_string())
        .fetch_one(reader.executor())
        .await?;
    Ok(count)
}

const SELECT_STATE: &str = "SELECT failed_count, locked_until, lock_count
    FROM account_lockouts WHERE user_id = ?1 AND client_ip = ?2";

const RECORD_FAILURE: &str = "INSERT INTO account_lockouts (
        user_id, client_ip, failed_count, first_failed_at, last_failed_at, locked_until,
        lock_count, updated_at
    ) VALUES (
        ?1, ?5, 1, ?2, ?2,
        CASE WHEN 1 >= ?3 THEN ?4 ELSE NULL END,
        CASE WHEN 1 >= ?3 THEN 1 ELSE 0 END,
        ?2
    )
    ON CONFLICT (user_id, client_ip) DO UPDATE SET
        failed_count = CASE
            WHEN locked_until > ?2 THEN failed_count
            WHEN locked_until IS NOT NULL THEN 1
            ELSE failed_count + 1 END,
        first_failed_at = CASE
            WHEN locked_until > ?2 THEN first_failed_at
            WHEN locked_until IS NOT NULL OR failed_count = 0 OR first_failed_at IS NULL THEN ?2
            ELSE first_failed_at END,
        last_failed_at = CASE WHEN locked_until > ?2 THEN last_failed_at ELSE ?2 END,
        lock_count = CASE
            WHEN locked_until > ?2 THEN lock_count
            WHEN (CASE WHEN locked_until IS NOT NULL THEN 1 ELSE failed_count + 1 END) >= ?3
                THEN lock_count + 1
            ELSE lock_count END,
        locked_until = CASE
            WHEN locked_until > ?2 THEN locked_until
            WHEN (CASE WHEN locked_until IS NOT NULL THEN 1 ELSE failed_count + 1 END) >= ?3
                THEN ?4
            ELSE NULL END,
        updated_at = ?2
    RETURNING failed_count, locked_until, lock_count";

const RESET: &str = "UPDATE account_lockouts
    SET failed_count = 0, first_failed_at = NULL, last_failed_at = NULL, locked_until = NULL,
        updated_at = ?2
    WHERE user_id = ?1 AND client_ip = ?3";

// Rows of other client addresses that are neither locked nor touched for a
// day carry nothing worth keeping; dropping them bounds the table.
const PRUNE_STALE: &str = "DELETE FROM account_lockouts
    WHERE user_id = ?1 AND client_ip <> ?2
      AND (locked_until IS NULL OR locked_until <= ?3) AND updated_at < ?4";

const CLEAR: &str = "UPDATE account_lockouts
    SET failed_count = 0, first_failed_at = NULL, last_failed_at = NULL, locked_until = NULL,
        cleared_at = ?2, cleared_by = ?3, updated_at = ?2
    WHERE user_id = ?1 AND (failed_count > 0 OR locked_until IS NOT NULL)";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockoutPolicy {
    max_attempts: u32,
    minutes: u32,
}

impl LockoutPolicy {
    pub fn from_settings(settings: &AppSettings) -> Self {
        Self {
            max_attempts: settings.security.max_login_attempts.max(1),
            minutes: settings.security.login_lockout_minutes.max(1),
        }
    }

    pub const fn max_attempts(self) -> u32 {
        self.max_attempts
    }

    pub const fn minutes(self) -> u32 {
        self.minutes
    }

    fn locked_until(self, now: Timestamp) -> Timestamp {
        let until = now
            .get()
            .checked_add(Duration::minutes(i64::from(self.minutes)));
        until
            .and_then(|at| Timestamp::try_from(at).ok())
            .unwrap_or(Timestamp::MAX)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttemptMethod {
    Password,
    Totp,
    BackupCode,
    TrustedDevice,
}

impl AttemptMethod {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::Totp => "totp",
            Self::BackupCode => "backup_code",
            Self::TrustedDevice => "trusted_device",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttemptResult {
    Success,
    BadCredentials,
    UnknownIdentifier,
    Inactive,
    LockedOut,
    TotpRequired,
    TotpFailed,
}

impl AttemptResult {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::BadCredentials => "bad_credentials",
            Self::UnknownIdentifier => "unknown_identifier",
            Self::Inactive => "inactive",
            Self::LockedOut => "locked_out",
            Self::TotpRequired => "totp_required",
            Self::TotpFailed => "totp_failed",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct AttemptClient {
    pub ip: Option<String>,
    pub user_agent: Option<String>,
    pub request_id: Option<String>,
    /// The client address the lockout is keyed by (see
    /// `SessionClient::lock_address`); not recorded with the attempt.
    pub lock_address: Option<String>,
}

/// What a lockout counts against: one account as seen from one client
/// address. Failures from one address never lock the account for another,
/// so nobody can lock a stranger out from afar. An unknown address counts
/// as the empty address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockKey<'a> {
    pub user_id: UserId,
    client_ip: &'a str,
}

impl<'a> LockKey<'a> {
    pub fn new(user_id: UserId, client_ip: Option<&'a str>) -> Self {
        let client_ip = client_ip.unwrap_or_default();
        let end = client_ip
            .char_indices()
            .nth(MAX_IP_CHARS)
            .map_or(client_ip.len(), |(at, _)| at);
        Self {
            user_id,
            client_ip: &client_ip[..end],
        }
    }

    pub fn of(user_id: UserId, client: &'a AttemptClient) -> Self {
        Self::new(user_id, client.lock_address.as_deref())
    }

    pub const fn client_ip(&self) -> &str {
        self.client_ip
    }
}

pub struct LoginAttempt<'a> {
    pub identifier: &'a NormalizedIdentifier,
    pub user_id: Option<UserId>,
    pub method: AttemptMethod,
    pub result: AttemptResult,
    pub client: &'a AttemptClient,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockState {
    pub failed_count: u32,
    pub locked_until: Option<Timestamp>,
    pub lock_count: u32,
}

impl LockState {
    pub fn active_until(&self, now: Timestamp) -> Option<Timestamp> {
        self.locked_until.filter(|until| *until > now)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureOutcome {
    Counted(LockState),
    LockedNow(LockState),
}

pub async fn record_attempt(
    tx: &mut WriteTx<'_>,
    clock: &dyn Clock,
    attempt: &LoginAttempt<'_>,
) -> Result<(), LoginError> {
    let now = Timestamp::try_from(clock.now())?;
    sqlx::query(INSERT_ATTEMPT)
        .bind(LoginAttemptId::generate(clock).to_string())
        .bind(now.to_string())
        .bind(attempt.identifier.as_str())
        .bind(attempt.user_id.map(|id| id.to_string()))
        .bind(attempt.method.as_str())
        .bind(attempt.result.as_str())
        .bind(bounded(attempt.client.ip.as_deref(), MAX_IP_CHARS))
        .bind(bounded(
            attempt.client.user_agent.as_deref(),
            MAX_USER_AGENT_CHARS,
        ))
        .bind(bounded(
            attempt.client.request_id.as_deref(),
            MAX_REQUEST_ID_CHARS,
        ))
        .execute(tx.executor())
        .await?;
    Ok(())
}

pub async fn state_in_tx(
    tx: &mut WriteTx<'_>,
    key: LockKey<'_>,
) -> Result<Option<LockState>, LoginError> {
    let row = sqlx::query(SELECT_STATE)
        .bind(key.user_id.to_string())
        .bind(key.client_ip)
        .fetch_optional(tx.executor())
        .await?;
    row.as_ref().map(state_from).transpose()
}

pub async fn record_failure(
    tx: &mut WriteTx<'_>,
    key: LockKey<'_>,
    now: Timestamp,
    policy: LockoutPolicy,
) -> Result<FailureOutcome, LoginError> {
    let stale_before = now
        .get()
        .checked_sub(Duration::days(1))
        .and_then(|at| Timestamp::try_from(at).ok())
        .unwrap_or(now);
    sqlx::query(PRUNE_STALE)
        .bind(key.user_id.to_string())
        .bind(key.client_ip)
        .bind(now.to_string())
        .bind(stale_before.to_string())
        .execute(tx.executor())
        .await?;
    let prior = state_in_tx(tx, key).await?;
    let row = sqlx::query(RECORD_FAILURE)
        .bind(key.user_id.to_string())
        .bind(now.to_string())
        .bind(i64::from(policy.max_attempts))
        .bind(policy.locked_until(now).to_string())
        .bind(key.client_ip)
        .fetch_one(tx.executor())
        .await?;
    let state = state_from(&row)?;
    let was_locked = prior.is_some_and(|prior| prior.active_until(now).is_some());
    if !was_locked && state.active_until(now).is_some() {
        Ok(FailureOutcome::LockedNow(state))
    } else {
        Ok(FailureOutcome::Counted(state))
    }
}

/// Clears the failures of one client address after it proved the
/// credentials; other addresses keep theirs.
pub async fn reset(
    tx: &mut WriteTx<'_>,
    key: LockKey<'_>,
    now: Timestamp,
) -> Result<(), LoginError> {
    sqlx::query(RESET)
        .bind(key.user_id.to_string())
        .bind(now.to_string())
        .bind(key.client_ip)
        .execute(tx.executor())
        .await?;
    Ok(())
}

/// Clears the account's failures and locks for every client address.
pub async fn clear(
    tx: &mut WriteTx<'_>,
    user_id: UserId,
    cleared_by: Option<UserId>,
    now: Timestamp,
) -> Result<bool, LoginError> {
    let updated = sqlx::query(CLEAR)
        .bind(user_id.to_string())
        .bind(now.to_string())
        .bind(cleared_by.map(|id| id.to_string()))
        .execute(tx.executor())
        .await?;
    Ok(updated.rows_affected() > 0)
}

fn state_from(row: &SqliteRow) -> Result<LockState, LoginError> {
    let failed_count: i64 = column(row, "failed_count")?;
    let lock_count: i64 = column(row, "lock_count")?;
    let locked_until: Option<String> = column(row, "locked_until")?;
    Ok(LockState {
        failed_count: u32::try_from(failed_count).map_err(|_| invariant("failed_count"))?,
        locked_until: locked_until
            .map(|text| text.parse().map_err(|_| invariant("locked_until")))
            .transpose()?,
        lock_count: u32::try_from(lock_count).map_err(|_| invariant("lock_count"))?,
    })
}

fn column<'r, T>(row: &'r SqliteRow, name: &'static str) -> Result<T, LoginError>
where
    T: sqlx::Decode<'r, sqlx::Sqlite> + sqlx::Type<sqlx::Sqlite>,
{
    row.try_get(name).map_err(|_| invariant(name))
}

const fn invariant(column: &'static str) -> LoginError {
    LoginError::RepositoryInvariant { column }
}

fn bounded(value: Option<&str>, max_chars: usize) -> Option<String> {
    value.map(|value| value.chars().take(max_chars).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_lockout_expiry_saturates_instead_of_failing_for_extreme_minutes() {
        let now = Timestamp::try_from(time::macros::datetime!(2026-01-01 00:00 UTC)).unwrap();
        let mut settings = AppSettings::defaults();
        settings.security.login_lockout_minutes = u32::MAX;
        let policy = LockoutPolicy::from_settings(&settings);
        assert_eq!(policy.locked_until(now), Timestamp::MAX);
        settings.security.login_lockout_minutes = 10;
        let policy = LockoutPolicy::from_settings(&settings);
        assert_eq!(
            policy.locked_until(now).get(),
            time::macros::datetime!(2026-01-01 00:10 UTC)
        );
    }

    #[test]
    fn unit_lock_key_bounds_the_client_address_and_maps_unknown_to_empty() {
        let user: UserId = "01890000-0000-7000-8000-000000000000".parse().unwrap();
        assert_eq!(LockKey::new(user, None).client_ip(), "");
        assert_eq!(
            LockKey::new(user, Some("203.0.113.7")).client_ip(),
            "203.0.113.7"
        );
        let long = "a".repeat(80);
        assert_eq!(
            LockKey::new(user, Some(&long)).client_ip().chars().count(),
            MAX_IP_CHARS
        );
        let client = AttemptClient {
            lock_address: Some("2001:db8::1".to_owned()),
            ..AttemptClient::default()
        };
        assert_eq!(LockKey::of(user, &client).client_ip(), "2001:db8::1");
    }
}
