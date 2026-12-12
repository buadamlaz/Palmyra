//! Mail an owner sends about one of their public links: share recipients and
//! receive-link invites. Both kinds share the limits below and the outbox
//! batch key that counts them. The mails never carry a message written by
//! the sender and never the link password.

use std::fmt;

use serde::Serialize;
use serde_json::Value;
use sqlx::sqlite::SqliteRow;
use sqlx::{Row, Sqlite, SqliteConnection};
use time::Duration;
use utoipa::ToSchema;

use crate::domain::email::Email;
use crate::domain::normalize::normalize;
use crate::domain::time::Timestamp;
use crate::features::settings::model::AppSettings;
use crate::features::users::model::UserId;
use crate::infra::db::{DbError, WriteTx};

use super::error::EmailError;
use super::model::{LocalePreference, MailParams, NewMail, OutboxId, Recipient};
use super::EmailService;

/// Addresses one link may hold (recipients of a share, invites of a
/// receive link).
pub const MAX_LINK_ADDRESSES: usize = 20;
/// Link mails one user may queue in [`LINK_MAIL_WINDOW`], both kinds together.
pub const HOURLY_LINK_MAILS: usize = 50;
pub const LINK_MAIL_WINDOW: Duration = Duration::hours(1);
/// One owner mails the same address at most this often, whichever of their
/// links the mail is about.
pub const ADDRESS_COOLDOWN: Duration = Duration::minutes(15);

pub const SCOPE_USER_HOURLY: &str = "link_mail.user_hourly";
pub const SCOPE_RECIPIENT_COOLDOWN: &str = "link_mail.recipient_cooldown";
pub const SCOPE_INSTANCE_HOURLY: &str = "link_mail.instance_hourly";

/// Link mails of every user are queued under batch keys matching this
/// pattern; the instance-wide hourly count reads them through the partial
/// index `ix_email_outbox_link_mail`.
const LINK_MAIL_BATCHES: &str = "link-mail:*";

const RECENT_TO_OWNER: &str = "SELECT to_email, created_at FROM email_outbox
      WHERE batch_key = ?1 AND created_at > ?2 ORDER BY created_at DESC";

const INSTANCE_QUEUED: &str = "SELECT created_at FROM email_outbox
      WHERE batch_key GLOB 'link-mail:*' AND created_at > ?1 ORDER BY created_at";

const CANCEL_OWNER_QUEUED: &str = "UPDATE email_outbox
       SET state = 'canceled', updated_at = ?2,
           token_ciphertext = NULL, token_nonce = NULL, key_version = NULL
     WHERE batch_key = ?1 AND state IN ('pending', 'sending')";

/// Whether the administrator lets users mail their links.
pub fn enabled(settings: &AppSettings) -> bool {
    settings.public_links.link_mail_enabled
}

/// The last mail to one address: `pending` once queued, then `sent` or
/// `failed` as the outbox settles it; `skipped_no_smtp` when no mail server
/// was configured at the time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LinkMailState {
    Pending,
    Sent,
    Failed,
    SkippedNoSmtp,
}

impl LinkMailState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Sent => "sent",
            Self::Failed => "failed",
            Self::SkippedNoSmtp => "skipped_no_smtp",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        [Self::Pending, Self::Sent, Self::Failed, Self::SkippedNoSmtp]
            .into_iter()
            .find(|state| state.as_str() == text)
    }
}

/// A refused mail: which limit and how many seconds until it allows one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkMailLimit {
    pub scope: &'static str,
    pub retry_after: u64,
}

impl fmt::Display for LinkMailLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} reached; retry in {}s", self.scope, self.retry_after)
    }
}

/// The outbox batch every link mail of one user is queued under.
pub fn batch_key(owner: UserId) -> String {
    format!("link-mail:{owner}")
}

/// The request's address list is not a list of valid addresses, or names
/// more than [`MAX_LINK_ADDRESSES`] distinct ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidAddresses;

/// Valid addresses, duplicates (by normalized form) removed, request order kept.
pub fn parse_addresses(values: Vec<Value>) -> Result<Vec<Email>, InvalidAddresses> {
    let mut parsed: Vec<Email> = Vec::new();
    for value in values {
        let Value::String(text) = value else {
            return Err(InvalidAddresses);
        };
        let email = Email::parse(text.trim()).map_err(|_| InvalidAddresses)?;
        if parsed
            .iter()
            .any(|known| known.normalized() == email.normalized())
        {
            continue;
        }
        if parsed.len() == MAX_LINK_ADDRESSES {
            return Err(InvalidAddresses);
        }
        parsed.push(email);
    }
    Ok(parsed)
}

fn seconds_until(at: time::OffsetDateTime, now: Timestamp) -> u64 {
    u64::try_from((at - now.get()).whole_seconds().max(1)).unwrap_or(1)
}

/// Refuses a mail to an address that was mailed less than
/// [`ADDRESS_COOLDOWN`] ago.
fn cooldown(last_mailed: Option<Timestamp>, now: Timestamp) -> Option<LinkMailLimit> {
    let last = last_mailed?;
    let open_at = last.get() + ADDRESS_COOLDOWN;
    (open_at > now.get()).then(|| LinkMailLimit {
        scope: SCOPE_RECIPIENT_COOLDOWN,
        retry_after: seconds_until(open_at, now),
    })
}

/// Refuses a mail to `to` while the owner mailed the same address, about
/// any of their links, less than [`ADDRESS_COOLDOWN`] ago. The outbox is
/// the record, so removing and adding the address again, or naming it on
/// another link, does not reopen it early.
pub async fn address_cooldown(
    connection: &mut SqliteConnection,
    owner: UserId,
    to: &Email,
    now: Timestamp,
) -> Result<Option<LinkMailLimit>, DbError> {
    let since = Timestamp::try_from(now.get() - ADDRESS_COOLDOWN).unwrap_or(now);
    let recent: Vec<(String, String)> = sqlx::query_as(RECENT_TO_OWNER)
        .bind(batch_key(owner))
        .bind(since.to_string())
        .fetch_all(connection)
        .await?;
    let last = recent
        .iter()
        .find(|(address, _)| normalize(address) == to.normalized())
        .and_then(|(_, at)| at.parse::<Timestamp>().ok());
    Ok(cooldown(last, now))
}

/// Refuses `needed` more mails when they would take the owner past
/// [`HOURLY_LINK_MAILS`], or the instance past `instance_limit`, in the
/// rolling window.
pub async fn hourly_room(
    connection: &mut SqliteConnection,
    owner: UserId,
    now: Timestamp,
    needed: usize,
    instance_limit: u32,
) -> Result<Option<LinkMailLimit>, DbError> {
    if needed == 0 {
        return Ok(None);
    }
    let since = Timestamp::try_from(now.get() - LINK_MAIL_WINDOW).unwrap_or(now);
    let queued: Vec<String> = sqlx::query_scalar(
        "SELECT created_at FROM email_outbox
          WHERE batch_key = ?1 AND created_at > ?2 ORDER BY created_at",
    )
    .bind(batch_key(owner))
    .bind(since.to_string())
    .fetch_all(&mut *connection)
    .await?;
    if let Some(limit) = window_room(&queued, needed, HOURLY_LINK_MAILS, now, SCOPE_USER_HOURLY) {
        return Ok(Some(limit));
    }
    debug_assert_eq!(LINK_MAIL_BATCHES, "link-mail:*");
    let everyone: Vec<String> = sqlx::query_scalar(INSTANCE_QUEUED)
        .bind(since.to_string())
        .fetch_all(connection)
        .await?;
    let cap = usize::try_from(instance_limit).unwrap_or(usize::MAX);
    Ok(window_room(
        &everyone,
        needed,
        cap,
        now,
        SCOPE_INSTANCE_HOURLY,
    ))
}

/// `queued` holds the creation times inside the window, oldest first.
fn window_room(
    queued: &[String],
    needed: usize,
    cap: usize,
    now: Timestamp,
    scope: &'static str,
) -> Option<LinkMailLimit> {
    let total = queued.len().saturating_add(needed);
    if total <= cap {
        return None;
    }
    // Room opens once enough of the oldest queued mails leave the window;
    // a request larger than the cap waits a whole window.
    let leaving = total - cap - 1;
    let open_at = queued
        .get(leaving)
        .and_then(|at| at.parse::<Timestamp>().ok())
        .map_or(now.get() + LINK_MAIL_WINDOW, |at| {
            at.get() + LINK_MAIL_WINDOW
        });
    Some(LinkMailLimit {
        scope,
        retry_after: seconds_until(open_at, now),
    })
}

/// Cancels every link mail of `owner` still waiting in the outbox, as when
/// the account is deactivated. Returns how many were canceled.
pub async fn cancel_owner_queued(
    connection: &mut SqliteConnection,
    owner: UserId,
    now: Timestamp,
) -> Result<u64, DbError> {
    let result = sqlx::query(CANCEL_OWNER_QUEUED)
        .bind(batch_key(owner))
        .bind(now.to_string())
        .execute(connection)
        .await?;
    Ok(result.rows_affected())
}

/// The owner's display name, as the other mails show it: first and last
/// name, or the username when both are empty.
pub async fn sender_name(
    connection: &mut SqliteConnection,
    owner: UserId,
) -> Result<String, DbError> {
    let row: Option<(String, String, String)> =
        sqlx::query_as("SELECT first_name, last_name, username FROM users WHERE id = ?1")
            .bind(owner.to_string())
            .fetch_optional(connection)
            .await?;
    let Some((first, last, username)) = row else {
        return Ok(String::new());
    };
    let full = format!("{} {}", first.trim(), last.trim());
    let full = full.trim();
    Ok(if full.is_empty() {
        username
    } else {
        full.to_owned()
    })
}

/// One round of mails about a link: the same parameters for every address.
pub struct LinkMail<'a> {
    pub owner: UserId,
    pub params: &'a MailParams,
    /// A mail server is configured; without one nothing is queued and the
    /// address is recorded as `skipped_no_smtp`.
    pub smtp: bool,
    pub now: Timestamp,
}

/// One stored address of a link with its last mail.
#[derive(Debug, Clone)]
pub struct AddressRow {
    pub id: String,
    pub email: String,
    pub email_normalized: String,
    pub added_at: Timestamp,
    pub last_mailed_at: Option<Timestamp>,
    pub mail_count: i64,
    pub state: Option<LinkMailState>,
    pub outbox_id: Option<String>,
}

/// The statements for one table of link addresses.
pub struct AddressBook {
    list: &'static str,
    find: &'static str,
    insert: &'static str,
    mark: &'static str,
    delete: &'static str,
    outbox_ids: &'static str,
    last_outbox: &'static str,
    delete_all: &'static str,
}

// A queued mail reports the outbox outcome; a canceled one counts as failed.
// An outbox row that is gone (it was never kept, or was removed by hand)
// reports `sent`: it left the queue and nothing says it failed.
macro_rules! address_book {
    ($table:literal, $parent:literal, $added:literal, $last:literal, $count:literal, $state:literal) => {
        AddressBook {
            list: concat!(
                "SELECT a.id, a.email, a.email_normalized, a.",
                $added,
                " AS added_at, a.",
                $last,
                " AS last_at, a.",
                $count,
                " AS mail_count, CASE WHEN a.",
                $state,
                " = 'pending' THEN COALESCE((SELECT CASE o.state WHEN 'sent' THEN 'sent' \
                 WHEN 'failed' THEN 'failed' WHEN 'canceled' THEN 'failed' ELSE 'pending' END \
                 FROM email_outbox o WHERE o.id = a.last_outbox_id), 'sent') ELSE a.",
                $state,
                " END AS state, a.last_outbox_id FROM ",
                $table,
                " a WHERE a.",
                $parent,
                " = ?1 ORDER BY a.",
                $added,
                ", a.id"
            ),
            find: concat!(
                "SELECT a.id, a.email, a.email_normalized, a.",
                $added,
                " AS added_at, a.",
                $last,
                " AS last_at, a.",
                $count,
                " AS mail_count, CASE WHEN a.",
                $state,
                " = 'pending' THEN COALESCE((SELECT CASE o.state WHEN 'sent' THEN 'sent' \
                 WHEN 'failed' THEN 'failed' WHEN 'canceled' THEN 'failed' ELSE 'pending' END \
                 FROM email_outbox o WHERE o.id = a.last_outbox_id), 'sent') ELSE a.",
                $state,
                " END AS state, a.last_outbox_id FROM ",
                $table,
                " a WHERE a.",
                $parent,
                " = ?1 AND a.id = ?2"
            ),
            insert: concat!(
                "INSERT INTO ",
                $table,
                " (id, ",
                $parent,
                ", email, email_normalized, ",
                $added,
                ", ",
                $count,
                ") VALUES (?1, ?2, ?3, ?4, ?5, 0) ON CONFLICT DO NOTHING"
            ),
            mark: concat!(
                "UPDATE ",
                $table,
                " SET ",
                $state,
                " = ?1, ",
                $last,
                " = COALESCE(?2, ",
                $last,
                "), ",
                $count,
                " = ",
                $count,
                " + ?3, last_outbox_id = ?4 WHERE id = ?5"
            ),
            delete: concat!(
                "DELETE FROM ",
                $table,
                " WHERE ",
                $parent,
                " = ?1 AND id = ?2"
            ),
            outbox_ids: concat!(
                "SELECT last_outbox_id FROM ",
                $table,
                " WHERE ",
                $parent,
                " = ?1 AND last_outbox_id IS NOT NULL"
            ),
            last_outbox: concat!("SELECT last_outbox_id FROM ", $table, " WHERE id = ?1"),
            delete_all: concat!("DELETE FROM ", $table, " WHERE ", $parent, " = ?1"),
        }
    };
}

pub static SHARE_RECIPIENTS: AddressBook = address_book!(
    "share_recipients",
    "share_id",
    "added_at",
    "last_notified_at",
    "notify_count",
    "last_notify_state"
);

pub static REVERSE_SHARE_INVITES: AddressBook = address_book!(
    "reverse_share_invites",
    "reverse_share_id",
    "invited_at",
    "last_sent_at",
    "send_count",
    "last_send_state"
);

impl AddressBook {
    pub async fn list<'e, E>(&self, executor: E, parent: &str) -> Result<Vec<AddressRow>, DbError>
    where
        E: sqlx::Executor<'e, Database = Sqlite>,
    {
        let rows = sqlx::query(self.list)
            .bind(parent)
            .fetch_all(executor)
            .await?;
        rows.iter().map(address_from).collect()
    }

    pub async fn find<'e, E>(
        &self,
        executor: E,
        parent: &str,
        id: &str,
    ) -> Result<Option<AddressRow>, DbError>
    where
        E: sqlx::Executor<'e, Database = Sqlite>,
    {
        let row = sqlx::query(self.find)
            .bind(parent)
            .bind(id)
            .fetch_optional(executor)
            .await?;
        row.as_ref().map(address_from).transpose()
    }

    /// Returns `false` when the address is already on the link.
    pub async fn insert(
        &self,
        connection: &mut SqliteConnection,
        id: &str,
        parent: &str,
        email: &Email,
        at: Timestamp,
    ) -> Result<bool, DbError> {
        let result = sqlx::query(self.insert)
            .bind(id)
            .bind(parent)
            .bind(email.as_str())
            .bind(email.normalized())
            .bind(at.to_string())
            .execute(connection)
            .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Records a mail queued as `outbox`, or one skipped for want of a mail
    /// server (`None`).
    pub async fn mark(
        &self,
        connection: &mut SqliteConnection,
        id: &str,
        outbox: Option<OutboxId>,
        at: Timestamp,
    ) -> Result<(), DbError> {
        let (state, last, count) = match outbox {
            Some(_) => (LinkMailState::Pending, Some(at.to_string()), 1_i64),
            None => (LinkMailState::SkippedNoSmtp, None, 0),
        };
        sqlx::query(self.mark)
            .bind(state.as_str())
            .bind(last)
            .bind(count)
            .bind(outbox.map(|id| id.to_string()))
            .bind(id)
            .execute(connection)
            .await?;
        Ok(())
    }

    /// Queues the mail to the address stored as `row`, in the caller's
    /// transaction, and records it. Returns whether a mail was queued.
    ///
    /// A mail to the same row still waiting in the outbox is canceled
    /// first, so a row never has more than one mail queued and canceling
    /// its last mail (on removal or link deletion) cancels them all. An
    /// address the owner mailed within [`ADDRESS_COOLDOWN`] about another
    /// link is recorded but not mailed again.
    pub async fn send(
        &self,
        email: &EmailService,
        tx: &mut WriteTx<'_>,
        mail: &LinkMail<'_>,
        row: &str,
        to: Email,
    ) -> Result<bool, EmailError> {
        if mail.smtp
            && address_cooldown(tx.executor(), mail.owner, &to, mail.now)
                .await?
                .is_some()
        {
            return Ok(false);
        }
        let previous: Option<String> = sqlx::query_scalar(self.last_outbox)
            .bind(row)
            .fetch_optional(tx.executor())
            .await
            .map_err(DbError::from)?
            .flatten();
        if let Some(previous) = previous.and_then(|id| id.parse::<OutboxId>().ok()) {
            email.cancel_in_tx(tx, previous).await?;
        }
        let outbox = if mail.smtp {
            let queued = NewMail::new(
                mail.params.kind(),
                Recipient::new(to, None),
                LocalePreference::InstanceDefault,
                mail.params.clone(),
            )
            .with_batch_key(batch_key(mail.owner));
            Some(email.enqueue(tx, queued).await?)
        } else {
            None
        };
        self.mark(tx.executor(), row, outbox, mail.now).await?;
        Ok(outbox.is_some())
    }

    pub async fn delete(
        &self,
        connection: &mut SqliteConnection,
        parent: &str,
        id: &str,
    ) -> Result<bool, DbError> {
        let result = sqlx::query(self.delete)
            .bind(parent)
            .bind(id)
            .execute(connection)
            .await?;
        Ok(result.rows_affected() == 1)
    }

    /// The last queued mail of every address of a link.
    pub async fn outbox_ids(
        &self,
        connection: &mut SqliteConnection,
        parent: &str,
    ) -> Result<Vec<OutboxId>, DbError> {
        let ids: Vec<String> = sqlx::query_scalar(self.outbox_ids)
            .bind(parent)
            .fetch_all(connection)
            .await?;
        Ok(ids.iter().filter_map(|id| id.parse().ok()).collect())
    }

    pub async fn delete_all(
        &self,
        connection: &mut SqliteConnection,
        parent: &str,
    ) -> Result<u64, DbError> {
        let result = sqlx::query(self.delete_all)
            .bind(parent)
            .execute(connection)
            .await?;
        Ok(result.rows_affected())
    }
}

fn corrupt(column: &'static str) -> DbError {
    DbError::from(sqlx::Error::Decode(Box::new(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        format!("link address row has an invalid {column}"),
    ))))
}

fn address_from(row: &SqliteRow) -> Result<AddressRow, DbError> {
    let text = |name: &'static str| row.try_get::<String, _>(name).map_err(|_| corrupt(name));
    let optional = |name: &'static str| {
        row.try_get::<Option<String>, _>(name)
            .map_err(|_| corrupt(name))
    };
    let added_at = text("added_at")?.parse().map_err(|_| corrupt("added_at"))?;
    let last_mailed_at = optional("last_at")?
        .map(|at| at.parse().map_err(|_| corrupt("last_at")))
        .transpose()?;
    let state = optional("state")?
        .map(|state| LinkMailState::parse(&state).ok_or_else(|| corrupt("state")))
        .transpose()?;
    Ok(AddressRow {
        id: text("id")?,
        email: text("email")?,
        email_normalized: text("email_normalized")?,
        added_at,
        last_mailed_at,
        mail_count: row
            .try_get("mail_count")
            .map_err(|_| corrupt("mail_count"))?,
        state,
        outbox_id: optional("last_outbox_id")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    #[test]
    fn unit_link_mail_addresses_dedup_and_bound() {
        let parsed = parse_addresses(vec![
            Value::from(" Ada@Example.com "),
            Value::from("ada@example.com"),
            Value::from("bob@example.com"),
        ])
        .unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].as_str(), "Ada@Example.com");
        assert!(parse_addresses(vec![Value::from("not-an-address")]).is_err());
        assert!(parse_addresses(vec![Value::from(7)]).is_err());
        let twenty: Vec<Value> = (0..20)
            .map(|n| Value::from(format!("u{n}@example.com")))
            .collect();
        assert_eq!(parse_addresses(twenty.clone()).unwrap().len(), 20);
        let mut twenty_one = twenty;
        twenty_one.push(Value::from("extra@example.com"));
        assert_eq!(parse_addresses(twenty_one), Err(InvalidAddresses));
    }

    #[test]
    fn unit_link_mail_cooldown_window() {
        let now = at("2026-12-12T12:00:00.000Z");
        assert_eq!(cooldown(None, now), None);
        let limit = cooldown(Some(at("2026-12-12T11:50:00.000Z")), now).unwrap();
        assert_eq!(limit.scope, SCOPE_RECIPIENT_COOLDOWN);
        assert_eq!(limit.retry_after, 300);
        assert_eq!(cooldown(Some(at("2026-12-12T11:45:00.000Z")), now), None);
    }

    #[test]
    fn unit_link_mail_window_room_counts_against_the_cap() {
        let now = at("2026-12-12T12:00:00.000Z");
        let queued: Vec<String> = ["2026-12-12T11:10:00.000Z", "2026-12-12T11:20:00.000Z"]
            .iter()
            .map(|at| (*at).to_owned())
            .collect();
        assert_eq!(window_room(&queued, 1, 3, now, SCOPE_INSTANCE_HOURLY), None);
        let limit = window_room(&queued, 2, 3, now, SCOPE_INSTANCE_HOURLY).unwrap();
        assert_eq!(limit.scope, SCOPE_INSTANCE_HOURLY);
        // The oldest mail leaves the window at 12:10.
        assert_eq!(limit.retry_after, 600);
        let whole = window_room(&[], 5, 3, now, SCOPE_USER_HOURLY).unwrap();
        assert_eq!(whole.retry_after, 3600);
    }

    #[test]
    fn unit_link_mail_state_names() {
        for state in [
            LinkMailState::Pending,
            LinkMailState::Sent,
            LinkMailState::Failed,
            LinkMailState::SkippedNoSmtp,
        ] {
            assert_eq!(LinkMailState::parse(state.as_str()), Some(state));
            assert_eq!(
                serde_json::to_value(state).unwrap(),
                Value::from(state.as_str())
            );
        }
        assert_eq!(LinkMailState::parse("granted"), None);
    }
}
