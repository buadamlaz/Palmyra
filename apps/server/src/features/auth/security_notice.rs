//! A security notice mails the account owner when its password, two-factor
//! state or sessions change. It is queued in the transaction that makes the
//! change, so a rolled-back change sends nothing. A notice that cannot be
//! queued never fails the change itself: it is logged and skipped.

use crate::domain::email::Email;
use crate::domain::locale::LocaleCode;
use crate::features::auth::repo as accounts;
use crate::features::email::error::EmailError;
use crate::features::email::model::{
    LocalePreference, MailKind, MailParams, NewMail, Recipient, SecurityEvent,
};
use crate::features::email::EmailService;
use crate::features::users::model::User;
use crate::infra::db::WriteTx;

/// Queues a notice about `event` to `user`, in the user's own language.
pub async fn notify_in_tx(
    email: &EmailService,
    tx: &mut WriteTx<'_>,
    user: &User,
    event: SecurityEvent,
) {
    if let Err(error) = queue(email, tx, user, event).await {
        tracing::warn!(event = event.as_str(), %error, "security notice was not queued");
    }
}

async fn queue(
    email: &EmailService,
    tx: &mut WriteTx<'_>,
    user: &User,
    event: SecurityEvent,
) -> Result<(), EmailError> {
    let Ok(address) = Email::parse(&user.email) else {
        return Ok(());
    };
    let locale = accounts::account(&mut *tx.executor(), user.id)
        .await
        .ok()
        .flatten()
        .and_then(|account| account.locale.parse::<LocaleCode>().ok())
        .map_or(LocalePreference::InstanceDefault, LocalePreference::Account);
    let mail = NewMail::new(
        MailKind::SecurityNotification,
        Recipient::new(address, display_name(user).as_deref()),
        locale,
        MailParams::SecurityNotification { event },
    );
    email.enqueue(tx, mail).await.map(|_| ())
}

fn display_name(user: &User) -> Option<String> {
    let full = format!("{} {}", user.first_name.trim(), user.last_name.trim());
    let full = full.trim();
    (!full.is_empty()).then(|| full.to_owned())
}
