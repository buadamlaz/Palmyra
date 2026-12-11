//! The anonymous side of a reverse share: the upload page, the password
//! gate, the upload session cookie and the uploads it authorizes.

use std::sync::Arc;

use http::HeaderMap;

use crate::domain::clock::Clock;
use crate::domain::email::Email;
use crate::domain::locale::LocaleCode;
use crate::domain::secret::Secret;
use crate::domain::time::Timestamp;
use crate::features::audit::actions;
use crate::features::audit::model::{
    Actor, AuditEvent, ClientMetadata, Outcome, Target, TargetType,
};
use crate::features::audit::service::AuditService;
use crate::features::email::model::{
    DisplayText, FileNames, LocalePreference, MailKind, MailParams, NewMail, Recipient,
};
use crate::features::email::EmailService;
use crate::features::settings::SettingsHandle;
use crate::features::transfers::model::{
    CreateTransferSessionRequest, TransferOwner, TransferSessionId, TransferSessionView,
    TransferTarget, TransferTargetKind, ValidatedSession, SESSION_TTL,
};
use crate::features::transfers::TransferService;
use crate::features::users::model::UserId;
use crate::infra::crypto::password::{verify_password, DummyPasswordHash, PasswordVerification};
use crate::infra::crypto::token::Token;
use crate::infra::crypto::CryptoError;
use crate::infra::db::{DbPools, WriteTx};
use crate::infra::http::cookies::{self, CookiePolicy};
use crate::storage::provider::StorageProvider;

use super::error::ReverseShareError;
use super::intake;
use super::model::{
    bounded_text, cookie_name, CreateReverseShareTransferRequest, FieldPolicy, PasswordFailureId,
    PublicReverseShare, ReverseShareRecord, StartUploadSessionRequest, UploadSessionId,
    UploadSessionView, CLIENT_FAILURE_BUDGET, CLIENT_FAILURE_WINDOW,
    MAX_SUBMISSION_DESCRIPTION_CHARS, MAX_UPLOADER_NAME_CHARS, PASSWORD_FAILURE_BUDGET,
    PASSWORD_FAILURE_WINDOW, UPLOAD_SESSION_LIFETIME,
};
use super::repo::{self, NewUploadSession, UploadSessionRecord};

/// File names listed in the owner notification.
const NOTIFY_FILE_NAMES: i64 = 50;
/// Activity moves the session expiry at most this often.
const TOUCH_INTERVAL: time::Duration = time::Duration::minutes(5);

/// The upload session a request's cookie opens, with its link.
#[derive(Debug, Clone)]
pub struct Opened {
    pub record: ReverseShareRecord,
    pub session: UploadSessionRecord,
}

impl Opened {
    pub fn owner(&self) -> TransferOwner {
        TransferOwner::reverse_share(self.record.owner, self.session.id)
    }

    pub fn mount(&self) -> String {
        tus_mount(&self.record.alias)
    }
}

/// Where uploads of a link are created over TUS.
pub fn tus_mount(alias: &str) -> String {
    format!("/api/v1/public/reverse-shares/{alias}/uploads/tus")
}

/// A newly opened session; the token only travels in the cookie.
pub struct IssuedSession {
    pub cookie_name: String,
    pub token: Secret<String>,
    pub max_age_seconds: u64,
    pub view: UploadSessionView,
}

#[derive(Clone)]
pub struct PublicReverseShareService {
    pools: DbPools,
    clock: Arc<dyn Clock>,
    settings: SettingsHandle,
    audit: AuditService,
    transfers: TransferService,
    email: EmailService,
    storage: Arc<dyn StorageProvider>,
    cookies: CookiePolicy,
    dummy: Arc<DummyPasswordHash>,
}

pub struct PublicReverseShareParts {
    pub pools: DbPools,
    pub clock: Arc<dyn Clock>,
    pub settings: SettingsHandle,
    pub audit: AuditService,
    pub transfers: TransferService,
    pub email: EmailService,
    pub storage: Arc<dyn StorageProvider>,
    pub cookies: CookiePolicy,
}

impl PublicReverseShareService {
    pub fn new(parts: PublicReverseShareParts) -> Result<Self, CryptoError> {
        Ok(Self {
            pools: parts.pools,
            clock: parts.clock,
            settings: parts.settings,
            audit: parts.audit,
            transfers: parts.transfers,
            email: parts.email,
            storage: parts.storage,
            cookies: parts.cookies,
            dummy: Arc::new(DummyPasswordHash::new()?),
        })
    }

    pub const fn cookie_policy(&self) -> CookiePolicy {
        self.cookies
    }

    fn now(&self) -> Result<Timestamp, ReverseShareError> {
        Ok(Timestamp::try_from(self.clock.now())?)
    }

    async fn find(
        &self,
        alias: &str,
    ) -> Result<Option<(ReverseShareRecord, bool)>, ReverseShareError> {
        match normalize_alias(alias) {
            Some(alias) => repo::find_by_alias(self.pools.reader().executor(), &alias).await,
            None => Ok(None),
        }
    }

    /// The link, refused with one uniform answer when it takes no uploads.
    async fn open_link(
        &self,
        alias: &str,
        now: Timestamp,
    ) -> Result<ReverseShareRecord, ReverseShareError> {
        let (record, owner_active) = self.find(alias).await?.ok_or(ReverseShareError::NotFound)?;
        if record.suspended_reason.as_deref() == Some("deleting") {
            return Err(ReverseShareError::NotFound);
        }
        intake::ensure_open(&record, owner_active, now)?;
        Ok(record)
    }

    async fn presented(
        &self,
        record: &ReverseShareRecord,
        headers: &HeaderMap,
        now: Timestamp,
    ) -> Result<Option<UploadSessionRecord>, ReverseShareError> {
        let Ok(Some(value)) = cookies::read(headers, &cookie_name(&record.public_id)) else {
            return Ok(None);
        };
        let Ok(token) = Token::decode(&value) else {
            return Ok(None);
        };
        let session = repo::find_session(
            self.pools.reader().executor(),
            token.digest().as_str(),
            record.id,
        )
        .await?;
        Ok(session.filter(|session| session.state == "active" && session.expires_at > now))
    }

    pub async fn meta(
        &self,
        alias: &str,
        headers: &HeaderMap,
    ) -> Result<PublicReverseShare, ReverseShareError> {
        let now = self.now()?;
        let record = self.open_link(alias, now).await?;
        let session_active = self.presented(&record, headers, now).await?.is_some();
        let usage =
            repo::committed_and_in_flight(self.pools.reader().executor(), record.id).await?;
        let instance = self.settings.load().quotas.max_file_size_bytes;
        Ok(PublicReverseShare {
            alias: record.alias.clone(),
            name: record.name.clone(),
            description: record.description.clone(),
            password_required: record.password_hash.is_some(),
            session_active,
            layout: record.layout,
            name_field: record.name_field,
            email_field: record.email_field,
            description_field: record.description_field,
            max_file_size_bytes: intake::effective_max_size(&record, instance)
                .and_then(|max| i64::try_from(max).ok()),
            max_files: record.max_files,
            remaining_files: record.max_files.map(|max| (max - usage.files).max(0)),
            max_total_bytes: record.max_total_bytes,
            remaining_bytes: intake::remaining_bytes(&record, usage),
            allowed_extensions: record.allowed_extensions.clone(),
            expires_at: record.expires_at.map(|at| at.to_string()),
        })
    }

    /// Checks the password once, validates the uploader's details against
    /// the link's field rules and opens an upload session.
    pub async fn start_session(
        &self,
        alias: &str,
        request: StartUploadSessionRequest,
        client: &ClientMetadata,
    ) -> Result<IssuedSession, ReverseShareError> {
        let now = self.now()?;
        let found = self.find(alias).await?.filter(|(record, owner_active)| {
            intake::ensure_open(record, *owner_active, now).is_ok()
        });
        if let Some((record, _)) = found
            .as_ref()
            .filter(|(record, _)| record.password_hash.is_some())
        {
            self.check_failure_budget(record, client, now).await?;
        }
        let stored = found
            .as_ref()
            .and_then(|(record, _)| record.password_hash.clone());
        let verified = self.verify(request.password.clone(), stored).await?;
        let Some((record, _)) = found else {
            // Unknown, closed and expired links answer after the same work.
            self.open_link(alias, now).await?;
            return Err(ReverseShareError::NotFound);
        };
        let protected = record.password_hash.is_some();
        if protected && !verified {
            self.record_failure(&record, client, now).await?;
            return Err(ReverseShareError::PasswordInvalid);
        }
        let details = Details::parse(&record, request)?;
        let token = Token::mint().map_err(|_| ReverseShareError::Crypto)?;
        let digest = token.digest();
        let id = UploadSessionId::generate(self.clock.as_ref());
        let expires_at = self.session_expiry(&record, now);
        self.pools
            .write_tx(
                self.clock.as_ref(),
                "reverse_shares.start_session",
                async |tx| {
                    let (current, owner_active) =
                        repo::find_by_id(tx.executor(), &record.id.to_string())
                            .await?
                            .ok_or(ReverseShareError::NotFound)?;
                    intake::ensure_open(&current, owner_active, now)?;
                    if current.password_hash != record.password_hash {
                        return Err(ReverseShareError::PasswordInvalid);
                    }
                    repo::insert_session(
                        tx.executor(),
                        &NewUploadSession {
                            id,
                            reverse_share: record.id,
                            token_hash: digest.as_str(),
                            uploader_name: details.name.as_deref(),
                            uploader_email: details.email.as_ref().map(Email::as_str),
                            uploader_email_normalized: details
                                .email
                                .as_ref()
                                .map(Email::normalized),
                            description: details.description.as_deref(),
                            locale: details.locale.as_str(),
                            password_verified_at: protected.then_some(now),
                            at: now,
                            expires_at,
                            ip: client.client_ip(),
                            user_agent: client.user_agent().map(|agent| truncate(agent, 512)),
                        },
                    )
                    .await?;
                    Ok::<_, ReverseShareError>(())
                },
            )
            .await?;
        Ok(IssuedSession {
            cookie_name: cookie_name(&record.public_id),
            token: token.encode(),
            max_age_seconds: max_age(now, expires_at),
            view: UploadSessionView {
                expires_at: expires_at.to_string(),
                files_uploaded: 0,
                bytes_uploaded: 0,
                completed: false,
            },
        })
    }

    fn session_expiry(&self, record: &ReverseShareRecord, now: Timestamp) -> Timestamp {
        let end = now
            .get()
            .checked_add(UPLOAD_SESSION_LIFETIME)
            .and_then(|at| Timestamp::try_from(at).ok())
            .unwrap_or(Timestamp::MAX);
        record.expires_at.map_or(end, |at| at.min(end))
    }

    async fn check_failure_budget(
        &self,
        record: &ReverseShareRecord,
        client: &ClientMetadata,
        now: Timestamp,
    ) -> Result<(), ReverseShareError> {
        if let Some(ip) = client.client_ip() {
            let since = before(now, CLIENT_FAILURE_WINDOW)?;
            let (failures, oldest) =
                repo::failures_from(self.pools.reader().executor(), record.id, ip, since).await?;
            if failures >= CLIENT_FAILURE_BUDGET {
                let retry_after = oldest
                    .map(|oldest| {
                        (oldest.get() + CLIENT_FAILURE_WINDOW - now.get()).whole_seconds()
                    })
                    .unwrap_or(1)
                    .max(1);
                return Err(ReverseShareError::FailureBudget {
                    retry_after: u64::try_from(retry_after).unwrap_or(1),
                });
            }
        }
        let since = before(now, PASSWORD_FAILURE_WINDOW)?;
        let (failures, oldest) =
            repo::failures_since(self.pools.reader().executor(), record.id, since).await?;
        if failures < PASSWORD_FAILURE_BUDGET {
            return Ok(());
        }
        let retry_after = oldest
            .map(|oldest| (oldest.get() + PASSWORD_FAILURE_WINDOW - now.get()).whole_seconds())
            .unwrap_or(1)
            .max(1);
        Err(ReverseShareError::FailureBudget {
            retry_after: u64::try_from(retry_after).unwrap_or(1),
        })
    }

    async fn record_failure(
        &self,
        record: &ReverseShareRecord,
        client: &ClientMetadata,
        now: Timestamp,
    ) -> Result<(), ReverseShareError> {
        let id = PasswordFailureId::generate(self.clock.as_ref());
        let prune_before = before(now, PASSWORD_FAILURE_WINDOW)?;
        self.pools
            .write_tx(
                self.clock.as_ref(),
                "reverse_shares.password_failure",
                async |tx| {
                    repo::record_failure(
                        tx.executor(),
                        id,
                        record.id,
                        now,
                        client.client_ip(),
                        prune_before,
                    )
                    .await
                },
            )
            .await
    }

    /// Always one Argon2id verification, against the link's hash or a
    /// dummy, so the time taken says nothing about the link.
    async fn verify(
        &self,
        password: Option<String>,
        stored: Option<String>,
    ) -> Result<bool, ReverseShareError> {
        let dummy = Arc::clone(&self.dummy);
        let password = Secret::new(password.unwrap_or_default());
        tokio::task::spawn_blocking(move || {
            let bytes = password.expose_secret().as_bytes();
            let Some(stored) = stored else {
                dummy.verify(bytes);
                return false;
            };
            match verify_password(bytes, &stored) {
                Ok(PasswordVerification::Verified { .. }) => true,
                Ok(PasswordVerification::Mismatch) => false,
                Err(_) => {
                    tracing::error!(
                        "a stored reverse share password hash is not a valid Argon2id PHC string"
                    );
                    dummy.verify(bytes);
                    false
                }
            }
        })
        .await
        .map_err(|_| ReverseShareError::Crypto)
    }

    /// The link and the session the request's cookie opens. Refuses closed
    /// links and missing, ended or expired sessions; slides the expiry.
    pub async fn open(
        &self,
        alias: &str,
        headers: &HeaderMap,
    ) -> Result<Opened, ReverseShareError> {
        let now = self.now()?;
        let record = self.open_link(alias, now).await?;
        let session = self
            .presented(&record, headers, now)
            .await?
            .ok_or(ReverseShareError::SessionRequired)?;
        if now.get() - session.last_activity_at.get() >= TOUCH_INTERVAL {
            let expires_at = self.session_expiry(&record, now);
            self.pools
                .write_tx(
                    self.clock.as_ref(),
                    "reverse_shares.touch_session",
                    async |tx| {
                        repo::touch_session(tx.executor(), session.id, expires_at, now).await
                    },
                )
                .await?;
        }
        Ok(Opened { record, session })
    }

    /// Plans an upload batch for the session's link. Every limit is checked
    /// inside the admitting transaction, counting files still on their way.
    pub async fn create_transfer(
        &self,
        opened: &Opened,
        request: CreateReverseShareTransferRequest,
    ) -> Result<TransferSessionView, ReverseShareError> {
        if self.storage.as_multipart().is_some() {
            return Err(ReverseShareError::ProviderUnsupported);
        }
        let validated = ValidatedSession::parse(CreateTransferSessionRequest {
            target: TransferTarget {
                kind: TransferTargetKind::MyFiles,
                folder_id: None,
            },
            files: request.files,
        })?;
        let instance = self.settings.load().quotas.max_file_size_bytes;
        let limit = intake::effective_max_size(&opened.record, instance);
        for file in &validated.files {
            if !file.directory.segments().is_empty() {
                return Err(ReverseShareError::invalid(&["files"]));
            }
            let size = file.size.ok_or(ReverseShareError::invalid(&["files"]))?;
            intake::check_size(limit, size.get())?;
            if !super::model::extension_allowed(
                opened.record.allowed_extensions.as_deref(),
                &file.name,
            ) {
                return Err(ReverseShareError::FileTypeNotAllowed);
            }
        }
        let now = self.now()?;
        let expires_at = Timestamp::try_from(now.get() + SESSION_TTL)?;
        let id = TransferSessionId::generate(self.clock.as_ref());
        let owner = opened.owner();
        let count = i64::try_from(validated.files.len()).unwrap_or(i64::MAX);
        let bytes = validated
            .files
            .iter()
            .filter_map(|file| file.size)
            .fold(0_i64, |sum, size| sum.saturating_add(size.to_i64()));
        let view = self
            .pools
            .write_tx(
                self.clock.as_ref(),
                "reverse_shares.create_transfer",
                async |tx| {
                    let record = self.recheck(tx, opened, now).await?;
                    let usage = repo::committed_and_in_flight(tx.executor(), record.id).await?;
                    intake::check_room(&record, usage, count, bytes)?;
                    Ok::<_, ReverseShareError>(
                        self.transfers
                            .admit(tx, owner, &validated, id, now, expires_at)
                            .await?,
                    )
                },
            )
            .await?;
        Ok(public_view(view, &opened.mount()))
    }

    /// The link and session again, inside the caller's transaction.
    async fn recheck(
        &self,
        tx: &mut WriteTx<'_>,
        opened: &Opened,
        now: Timestamp,
    ) -> Result<ReverseShareRecord, ReverseShareError> {
        let (record, owner_active) = repo::find_by_id(tx.executor(), &opened.record.id.to_string())
            .await?
            .ok_or(ReverseShareError::NotFound)?;
        intake::ensure_open(&record, owner_active, now)?;
        let session = repo::find_session_by_id(tx.executor(), opened.session.id)
            .await?
            .ok_or(ReverseShareError::SessionRequired)?;
        if session.state != "active" {
            return Err(ReverseShareError::SessionRequired);
        }
        Ok(record)
    }

    pub async fn complete_transfer(
        &self,
        opened: &Opened,
        id: TransferSessionId,
    ) -> Result<TransferSessionView, ReverseShareError> {
        let view = self.transfers.complete(opened.owner(), id).await?;
        Ok(public_view(view, &opened.mount()))
    }

    /// Ends the upload session once nothing is still uploading, and tells
    /// the owner when the link asks for it.
    pub async fn finish(
        &self,
        opened: &Opened,
        client: &ClientMetadata,
    ) -> Result<UploadSessionView, ReverseShareError> {
        let now = self.now()?;
        self.pools
            .write_tx(
                self.clock.as_ref(),
                "reverse_shares.finish_session",
                async |tx| {
                    let record = self.recheck(tx, opened, now).await?;
                    if repo::live_transfer_items(tx.executor(), opened.session.id).await? > 0 {
                        return Err(ReverseShareError::Transfer(
                            crate::features::transfers::error::TransferError::StateInvalid,
                        ));
                    }
                    let session = repo::find_session_by_id(tx.executor(), opened.session.id)
                        .await?
                        .ok_or(ReverseShareError::SessionRequired)?;
                    if !repo::complete_session(tx.executor(), session.id, now).await? {
                        return Err(ReverseShareError::SessionRequired);
                    }
                    let files = u64::try_from(session.files_uploaded).unwrap_or(0);
                    let notify = record.notify_owner && files > 0;
                    let notified = if notify {
                        self.notify_owner(tx, &record, &session).await?
                    } else {
                        false
                    };
                    let label = session.uploader_name.as_deref().unwrap_or("anonymous");
                    let event = AuditEvent::new(
                        actions::reverse_share_upload_completed(
                            files,
                            u64::try_from(session.bytes_uploaded).unwrap_or(0),
                            notified,
                        ),
                        Actor::anonymous(label),
                        Outcome::Success,
                        now,
                    )
                    .with_target(Target::new(TargetType::ReverseShare).id(&record.id.to_string()))
                    .with_client(client.clone());
                    self.audit.record_in_tx(tx, &event).await?;
                    Ok::<_, ReverseShareError>(UploadSessionView {
                        expires_at: session.expires_at.to_string(),
                        files_uploaded: session.files_uploaded,
                        bytes_uploaded: session.bytes_uploaded,
                        completed: true,
                    })
                },
            )
            .await
    }

    async fn notify_owner(
        &self,
        tx: &mut WriteTx<'_>,
        record: &ReverseShareRecord,
        session: &UploadSessionRecord,
    ) -> Result<bool, ReverseShareError> {
        let Some(owner) = owner_contact(tx, record.owner).await? else {
            return Ok(false);
        };
        let names = repo::session_file_names(tx.executor(), session.id, NOTIFY_FILE_NAMES).await?;
        let uploader = session
            .uploader_name
            .as_deref()
            .or(session.uploader_email.as_deref())
            .unwrap_or("");
        let link = record.name.as_deref().unwrap_or(&record.alias);
        let mail = NewMail::new(
            MailKind::ReverseShareOwnerNotify,
            Recipient::new(owner.email, owner.name.as_deref()),
            owner.locale,
            MailParams::ReverseShareOwnerNotify {
                uploader_name: DisplayText::new(uploader),
                link_name: DisplayText::new(link),
                file_names: FileNames::new(names),
            },
        );
        self.email.enqueue(tx, mail).await?;
        Ok(true)
    }
}

struct OwnerContact {
    email: Email,
    name: Option<String>,
    locale: LocalePreference,
}

async fn owner_contact(
    tx: &mut WriteTx<'_>,
    owner: UserId,
) -> Result<Option<OwnerContact>, ReverseShareError> {
    let row: Option<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT u.email, u.first_name, u.last_name, p.locale
           FROM users u LEFT JOIN user_preferences p ON p.user_id = u.id
          WHERE u.id = ?1 AND u.is_active = 1",
    )
    .bind(owner.to_string())
    .fetch_optional(tx.executor())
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

/// The uploader's details, checked against the link's field rules.
struct Details {
    name: Option<String>,
    email: Option<Email>,
    description: Option<String>,
    locale: LocaleCode,
}

impl Details {
    fn parse(
        record: &ReverseShareRecord,
        request: StartUploadSessionRequest,
    ) -> Result<Self, ReverseShareError> {
        let name = governed(
            record.name_field,
            bounded_text(
                request.uploader_name,
                MAX_UPLOADER_NAME_CHARS,
                "uploaderName",
                false,
            )?,
            "uploaderName",
        )?;
        let email = governed(
            record.email_field,
            bounded_text(request.uploader_email, 254, "uploaderEmail", false)?,
            "uploaderEmail",
        )?
        .map(|email| {
            Email::parse(&email).map_err(|_| ReverseShareError::invalid(&["uploaderEmail"]))
        })
        .transpose()?;
        let description = governed(
            record.description_field,
            bounded_text(
                request.description,
                MAX_SUBMISSION_DESCRIPTION_CHARS,
                "description",
                true,
            )?,
            "description",
        )?;
        let locale = match request.locale.as_deref() {
            None => LocaleCode::EnUs,
            Some(text) => text
                .parse::<LocaleCode>()
                .map_err(|_| ReverseShareError::invalid(&["locale"]))?,
        };
        Ok(Self {
            name,
            email,
            description,
            locale,
        })
    }
}

/// A hidden field must be absent, a required one present.
fn governed(
    policy: FieldPolicy,
    value: Option<String>,
    field: &'static str,
) -> Result<Option<String>, ReverseShareError> {
    match (policy, value) {
        (FieldPolicy::Hidden, Some(_)) | (FieldPolicy::Required, None) => {
            Err(ReverseShareError::invalid(&[field]))
        }
        (_, value) => Ok(value),
    }
}

/// The transfer view an anonymous uploader sees: uploads are created under
/// the link's own TUS mount, and stored ids are never shown.
fn public_view(mut view: TransferSessionView, mount: &str) -> TransferSessionView {
    for file in &mut view.files {
        file.file_id = None;
        if let Some(tus) = file.tus.as_mut() {
            tus.create_url = mount.to_owned();
        }
    }
    view
}

pub fn normalize_alias(text: &str) -> Option<String> {
    let alias = text.to_ascii_lowercase();
    let shaped = (3..=64).contains(&alias.len())
        && alias.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
        });
    shaped.then_some(alias)
}

fn before(now: Timestamp, span: time::Duration) -> Result<Timestamp, ReverseShareError> {
    let at = now
        .get()
        .checked_sub(span)
        .ok_or(ReverseShareError::RepositoryInvariant { column: "at" })?;
    Ok(Timestamp::try_from(at)?)
}

fn max_age(now: Timestamp, expires_at: Timestamp) -> u64 {
    u64::try_from((expires_at.get() - now.get()).whole_seconds().max(1)).unwrap_or(1)
}

fn truncate(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::{governed, normalize_alias, truncate};
    use crate::features::reverse_shares::model::FieldPolicy;

    #[test]
    fn unit_reverse_share_field_policies() {
        assert!(governed(FieldPolicy::Hidden, Some("x".into()), "f").is_err());
        assert!(governed(FieldPolicy::Hidden, None, "f").unwrap().is_none());
        assert!(governed(FieldPolicy::Required, None, "f").is_err());
        assert!(governed(FieldPolicy::Optional, None, "f")
            .unwrap()
            .is_none());
        assert_eq!(
            governed(FieldPolicy::Required, Some("x".into()), "f").unwrap(),
            Some("x".to_owned())
        );
    }

    #[test]
    fn unit_reverse_share_alias_and_truncation() {
        assert_eq!(normalize_alias("InBox").as_deref(), Some("inbox"));
        assert_eq!(normalize_alias("a/b"), None);
        assert_eq!(truncate("héllo", 2), "h");
    }
}
