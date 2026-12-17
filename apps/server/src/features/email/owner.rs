//! The owner of a link as the recipient of a mail about it.

use sqlx::SqliteConnection;

use crate::domain::email::Email;
use crate::domain::locale::LocaleCode;
use crate::features::users::model::UserId;

use super::model::{LocalePreference, Recipient};

/// File names listed in a mail to a link's owner.
pub const NOTIFY_FILE_NAMES: i64 = 50;
/// At most one mail per link about the same kind of activity in this
/// interval. Activity inside it sends nothing; the next mail lists everything
/// since the last one.
pub const NOTIFY_INTERVAL: time::Duration = time::Duration::minutes(10);

const OWNER_CONTACT: &str = "SELECT u.email, u.first_name, u.last_name, p.locale
       FROM users u LEFT JOIN user_preferences p ON p.user_id = u.id
      WHERE u.id = ?1 AND u.is_active = 1";

pub struct OwnerContact {
    pub email: Email,
    pub name: Option<String>,
    pub locale: LocalePreference,
}

impl OwnerContact {
    pub fn recipient(&self) -> Recipient {
        Recipient::new(self.email.clone(), self.name.as_deref())
    }
}

/// `None` when the account is inactive or its address does not parse.
pub async fn owner_contact(
    connection: &mut SqliteConnection,
    owner: UserId,
) -> Result<Option<OwnerContact>, sqlx::Error> {
    let row: Option<(String, String, String, Option<String>)> = sqlx::query_as(OWNER_CONTACT)
        .bind(owner.to_string())
        .fetch_optional(connection)
        .await?;
    let Some((email, first, last, locale)) = row else {
        return Ok(None);
    };
    let Ok(email) = Email::parse(&email) else {
        return Ok(None);
    };
    let name = format!("{first} {last}").trim().to_owned();
    let locale = locale
        .and_then(|locale| locale.parse::<LocaleCode>().ok())
        .map_or(LocalePreference::InstanceDefault, LocalePreference::Account);
    Ok(Some(OwnerContact {
        email,
        name: (!name.is_empty()).then_some(name),
        locale,
    }))
}
