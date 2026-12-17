use std::sync::Arc;

use http::StatusCode;
use sqlx::SqliteConnection;
use time::Duration;
use utoipa::openapi::path::Parameter;

use crate::domain::alias::Alias;
use crate::domain::clock::Clock;
use crate::domain::email::Email;
use crate::domain::secret::Secret;
use crate::domain::time::Timestamp;
use crate::features::audit::actions::{self, ShareFacts};
use crate::features::audit::model::{
    Actor, AuditEvent, ClientMetadata, Outcome, Target, TargetType,
};
use crate::features::audit::service::AuditService;
use crate::features::email::link_mail::{
    self, address_cooldown, hourly_room, sender_name, LinkMail, MAX_LINK_ADDRESSES,
    SHARE_RECIPIENTS,
};
use crate::features::email::model::{DisplayText, FileNames, MailParams, MAX_FILE_NAMES};
use crate::features::email::EmailService;
use crate::features::folders::{resolve_writable_folder, FolderError};
use crate::features::settings::snapshot::SettingsHandle;
use crate::features::users::model::UserId;
use crate::infra::crypto::hkdf::KeyRing;
use crate::infra::crypto::password::hash_password;
use crate::infra::db::{DbPools, WriteTx};
use crate::infra::http::error::ApiError;
use crate::infra::http::idempotency::{Claim, IdempotencyService, ReplayEnvelope};
use crate::infra::http::pagination::{
    cursor_parameter, limit_parameter, CursorKey, Page, PageRequest, QueryParams, SortAllowlist,
    SortDirection, SortField, SortKeyKind, SortValue, TotalCount,
};

use super::error::ShareError;
use super::model::{
    check_password, ItemSelection, NewShare, ShareChange, ShareDetail, ShareId, ShareItem,
    ShareItemId, ShareRecipientId, ShareRecipientView, ShareRecord, ShareState, ShareSummary,
    MAX_ITEMS, PUBLIC_ID_LEN,
};
use super::repo::{self, InsertShare, NewItem, StoredShare};

static SHARE_SORT_FIELDS: [SortField; 2] = [
    SortField::new("createdAt", "s.created_at", SortKeyKind::Text),
    SortField::new("updatedAt", "s.updated_at", SortKeyKind::Text),
];
static SHARE_SORT: SortAllowlist = SortAllowlist::new(&SHARE_SORT_FIELDS, 0, SortDirection::Desc);

const ALIAS_ATTEMPTS: usize = 8;
const PUBLIC_ID_ALPHABET: &[u8; 36] = b"abcdefghijklmnopqrstuvwxyz0123456789";
const PUBLIC_ID_UNBIASED_LIMIT: u8 = 252;

/// Who is acting, for the audit trail.
#[derive(Debug, Clone)]
pub struct ShareCaller {
    pub owner: UserId,
    pub username: String,
    pub client: ClientMetadata,
}

impl ShareCaller {
    fn actor(&self) -> Actor {
        Actor::user(&self.owner.to_string(), &self.username)
    }
}

#[derive(Clone)]
pub struct ShareService {
    pools: DbPools,
    clock: Arc<dyn Clock>,
    keys: Arc<KeyRing>,
    settings: SettingsHandle,
    audit: AuditService,
    idempotency: IdempotencyService,
    email: EmailService,
}

pub struct ListQuery {
    page: PageRequest,
}

impl ShareService {
    pub fn new(
        pools: DbPools,
        clock: Arc<dyn Clock>,
        keys: Arc<KeyRing>,
        settings: SettingsHandle,
        audit: AuditService,
        email: EmailService,
    ) -> Self {
        let idempotency =
            IdempotencyService::new(pools.clone(), Arc::clone(&clock), Arc::clone(&keys));
        Self {
            pools,
            clock,
            keys,
            settings,
            audit,
            idempotency,
            email,
        }
    }

    pub const fn idempotency(&self) -> &IdempotencyService {
        &self.idempotency
    }

    pub fn list_parameters() -> Vec<Parameter> {
        vec![
            SHARE_SORT.parameter(),
            cursor_parameter(),
            limit_parameter(),
        ]
    }

    pub fn list_query(&self, raw_query: Option<&str>) -> Result<ListQuery, ApiError> {
        let params = QueryParams::parse(raw_query);
        let page = PageRequest::from_query(&params, &SHARE_SORT, self.keys.as_ref())?;
        Ok(ListQuery { page })
    }

    fn now(&self) -> Result<Timestamp, ShareError> {
        Ok(Timestamp::try_from(self.clock.now())?)
    }

    pub async fn list(
        &self,
        owner: UserId,
        query: ListQuery,
    ) -> Result<Page<ShareSummary>, ShareError> {
        let now = self.now()?;
        let reader = self.pools.reader().executor();
        let records = repo::list(reader, owner, &query.page).await?;
        let total = repo::count(reader, owner).await?;
        let page = query.page.into_page(
            records,
            self.keys.as_ref(),
            cursor_key,
            TotalCount::Exact(total),
        );
        Ok(Page {
            items: page
                .items
                .into_iter()
                .map(|record| ShareSummary::new(record, now))
                .collect(),
            next_cursor: page.next_cursor,
            total_count: page.total_count,
        })
    }

    pub async fn detail(&self, owner: UserId, id: ShareId) -> Result<ShareDetail, ShareError> {
        let now = self.now()?;
        let reader = self.pools.reader().executor();
        let record = repo::find_owned(reader, owner, id)
            .await?
            .ok_or(ShareError::NotFound)?;
        let items = repo::items(reader, owner, id).await?;
        let recipients = SHARE_RECIPIENTS.list(reader, &id.to_string()).await?;
        Ok(detail_of(record, items, recipients, now))
    }

    pub async fn create(
        &self,
        caller: &ShareCaller,
        new: NewShare,
        claim: &Claim,
    ) -> Result<ShareDetail, ShareError> {
        let now = self.now()?;
        self.check_expiry(Some(new.expires_at), now)?;
        let password_hash = match &new.password {
            Some(password) => {
                check_password(password, self.link_password_min())?;
                Some(hash(password.clone()).await?)
            }
            None => None,
        };
        let public_id = public_id()?;
        let id = ShareId::generate(self.clock.as_ref());
        let detail = self
            .pools
            .write_tx(self.clock.as_ref(), "shares.create", async |tx| {
                let alias = choose_alias(tx.executor(), new.alias.as_ref()).await?;
                repo::insert(
                    tx.executor(),
                    &InsertShare {
                        id,
                        owner: caller.owner,
                        public_id: &public_id,
                        alias: alias.as_str(),
                        name: new.name.as_deref(),
                        description: new.description.as_deref(),
                        password_hash: password_hash
                            .as_ref()
                            .map(|hash| hash.expose_secret().as_str()),
                        expires_at: new.expires_at,
                        max_views: new.max_views,
                        max_downloads: new.max_downloads,
                        show_owner: new.show_owner,
                        notify_downloads: new.notify_downloads,
                        delete_on_expiry: new.delete_on_expiry,
                        at: now,
                    },
                )
                .await?;
                let added = self
                    .add_items_in_tx(tx, caller.owner, id, &new.items, now)
                    .await?;
                let (recipients, mailed) = self
                    .add_recipients_in_tx(
                        tx,
                        caller.owner,
                        id,
                        &new.recipients,
                        true,
                        "recipients",
                        now,
                    )
                    .await?;
                let detail = self
                    .detail_in_tx(tx.executor(), caller.owner, id, now)
                    .await?;
                let event = self.event(
                    caller,
                    actions::share_created(&ShareFacts {
                        items: added,
                        password: detail.share.password_protected,
                        expires: detail.share.expires_at.is_some(),
                        max_views: detail.share.max_views,
                        max_downloads: detail.share.max_downloads,
                    }),
                    id,
                    now,
                );
                self.audit.record_in_tx(tx, &event).await?;
                if recipients > 0 {
                    let event = self.event(
                        caller,
                        actions::share_recipients_changed(recipients, 0, mailed),
                        id,
                        now,
                    );
                    self.audit.record_in_tx(tx, &event).await?;
                }
                let body = serde_json::to_value(&detail)
                    .map_err(|_| ShareError::RepositoryInvariant { column: "response" })?;
                self.idempotency
                    .complete(tx, claim, &ReplayEnvelope::new(StatusCode::CREATED, body))
                    .await?;
                Ok::<_, ShareError>(detail)
            })
            .await?;
        Ok(detail)
    }

    pub async fn update(
        &self,
        caller: &ShareCaller,
        id: ShareId,
        change: ShareChange,
    ) -> Result<ShareDetail, ShareError> {
        let now = self.now()?;
        if let Some(expires_at) = change.expires_at {
            self.check_expiry(Some(expires_at), now)?;
        }
        self.pools
            .write_tx(self.clock.as_ref(), "shares.update", async |tx| {
                let current = repo::find_owned(tx.executor(), caller.owner, id)
                    .await?
                    .ok_or(ShareError::NotFound)?;
                let alias = match &change.alias {
                    Some(alias) if alias.as_str() != current.alias => {
                        if repo::alias_taken(tx.executor(), alias.as_str()).await? {
                            return Err(ShareError::AliasTaken);
                        }
                        alias.as_str().to_owned()
                    }
                    _ => current.alias.clone(),
                };
                let alias_changed = alias != current.alias;
                let expires_at = change.expires_at.unwrap_or(current.expires_at);
                // Without an expiry there is nothing to delete on: removing
                // the expiry turns the option off, asking for it is refused.
                let delete_on_expiry = match change.delete_on_expiry {
                    Some(true) if expires_at.is_none() => {
                        return Err(ShareError::invalid(&["deleteFilesOnExpiry"]));
                    }
                    Some(value) => value,
                    None => current.delete_on_expiry && expires_at.is_some(),
                };
                let stored = StoredShare {
                    name: change
                        .name
                        .as_ref()
                        .map_or(current.name.as_deref(), Option::as_deref),
                    description: change
                        .description
                        .as_ref()
                        .map_or(current.description.as_deref(), Option::as_deref),
                    expires_at,
                    max_views: change.max_views.unwrap_or(current.max_views),
                    max_downloads: change.max_downloads.unwrap_or(current.max_downloads),
                    is_active: change.is_active.unwrap_or(current.is_active),
                    show_owner: change.show_owner.unwrap_or(current.show_owner),
                    notify_downloads: change.notify_downloads.unwrap_or(current.notify_downloads),
                    delete_on_expiry,
                    alias: &alias,
                };
                repo::update(tx.executor(), caller.owner, id, &stored, now).await?;
                let revoked = if alias_changed || change.is_active == Some(false) {
                    repo::revoke_grants(tx.executor(), id, now).await?
                } else {
                    0
                };
                let detail = self
                    .detail_in_tx(tx.executor(), caller.owner, id, now)
                    .await?;
                let event = self.event(
                    caller,
                    actions::share_updated(&change.fields(), alias_changed, revoked),
                    id,
                    now,
                );
                self.audit.record_in_tx(tx, &event).await?;
                Ok::<_, ShareError>(detail)
            })
            .await
    }

    /// The administrator's minimum length for public link passwords.
    fn link_password_min(&self) -> usize {
        usize::try_from(
            self.settings
                .load()
                .security
                .public_link_password_min_length,
        )
        .unwrap_or(usize::MAX)
    }

    pub async fn set_password(
        &self,
        caller: &ShareCaller,
        id: ShareId,
        password: Option<String>,
    ) -> Result<ShareDetail, ShareError> {
        let now = self.now()?;
        let password_hash = match password {
            Some(password) => {
                check_password(&password, self.link_password_min())?;
                Some(hash(password).await?)
            }
            None => None,
        };
        self.pools
            .write_tx(self.clock.as_ref(), "shares.password", async |tx| {
                repo::set_password(
                    tx.executor(),
                    caller.owner,
                    id,
                    password_hash
                        .as_ref()
                        .map(|hash| hash.expose_secret().as_str()),
                    now,
                )
                .await?;
                let revoked = repo::revoke_grants(tx.executor(), id, now).await?;
                let detail = self
                    .detail_in_tx(tx.executor(), caller.owner, id, now)
                    .await?;
                let event = self.event(
                    caller,
                    actions::share_password_changed(password_hash.is_some(), revoked),
                    id,
                    now,
                );
                self.audit.record_in_tx(tx, &event).await?;
                Ok::<_, ShareError>(detail)
            })
            .await
    }

    pub async fn add_items(
        &self,
        caller: &ShareCaller,
        id: ShareId,
        items: ItemSelection,
    ) -> Result<ShareDetail, ShareError> {
        let now = self.now()?;
        self.pools
            .write_tx(self.clock.as_ref(), "shares.add_items", async |tx| {
                repo::find_owned(tx.executor(), caller.owner, id)
                    .await?
                    .ok_or(ShareError::NotFound)?;
                let added = self
                    .add_items_in_tx(tx, caller.owner, id, &items, now)
                    .await?;
                if added > 0 {
                    repo::touch(tx.executor(), caller.owner, id, now).await?;
                    let event = self.event(caller, actions::share_items_changed(added, 0), id, now);
                    self.audit.record_in_tx(tx, &event).await?;
                }
                self.detail_in_tx(tx.executor(), caller.owner, id, now)
                    .await
            })
            .await
    }

    pub async fn remove_item(
        &self,
        caller: &ShareCaller,
        id: ShareId,
        item: ShareItemId,
    ) -> Result<(), ShareError> {
        let now = self.now()?;
        self.pools
            .write_tx(self.clock.as_ref(), "shares.remove_item", async |tx| {
                repo::find_owned(tx.executor(), caller.owner, id)
                    .await?
                    .ok_or(ShareError::NotFound)?;
                if !repo::delete_item(tx.executor(), id, item).await? {
                    return Err(ShareError::ItemNotFound);
                }
                repo::touch(tx.executor(), caller.owner, id, now).await?;
                let event = self.event(caller, actions::share_items_changed(0, 1), id, now);
                self.audit.record_in_tx(tx, &event).await?;
                Ok::<_, ShareError>(())
            })
            .await
    }

    pub async fn delete(&self, caller: &ShareCaller, id: ShareId) -> Result<(), ShareError> {
        let now = self.now()?;
        self.pools
            .write_tx(self.clock.as_ref(), "shares.delete", async |tx| {
                let current = repo::find_owned(tx.executor(), caller.owner, id)
                    .await?
                    .ok_or(ShareError::NotFound)?;
                self.cancel_queued_mail(tx, id).await?;
                if !repo::delete(tx.executor(), caller.owner, id).await? {
                    return Err(ShareError::NotFound);
                }
                let event = self.event(
                    caller,
                    actions::share_deleted(current.view_count, current.download_count),
                    id,
                    now,
                );
                self.audit.record_in_tx(tx, &event).await?;
                Ok::<_, ShareError>(())
            })
            .await
    }

    /// Adds addresses to the share; with `notify` the newly added ones are
    /// mailed. Addresses already on the share are left alone.
    pub async fn add_recipients(
        &self,
        caller: &ShareCaller,
        id: ShareId,
        emails: Vec<Email>,
        notify: bool,
    ) -> Result<ShareDetail, ShareError> {
        let now = self.now()?;
        self.pools
            .write_tx(self.clock.as_ref(), "shares.add_recipients", async |tx| {
                repo::find_owned(tx.executor(), caller.owner, id)
                    .await?
                    .ok_or(ShareError::NotFound)?;
                let (added, mailed) = self
                    .add_recipients_in_tx(tx, caller.owner, id, &emails, notify, "emails", now)
                    .await?;
                if added > 0 {
                    let event = self.event(
                        caller,
                        actions::share_recipients_changed(added, 0, mailed),
                        id,
                        now,
                    );
                    self.audit.record_in_tx(tx, &event).await?;
                }
                self.detail_in_tx(tx.executor(), caller.owner, id, now)
                    .await
            })
            .await
    }

    pub async fn remove_recipient(
        &self,
        caller: &ShareCaller,
        id: ShareId,
        recipient: ShareRecipientId,
    ) -> Result<(), ShareError> {
        let now = self.now()?;
        self.pools
            .write_tx(self.clock.as_ref(), "shares.remove_recipient", async |tx| {
                repo::find_owned(tx.executor(), caller.owner, id)
                    .await?
                    .ok_or(ShareError::NotFound)?;
                let parent = id.to_string();
                let row = SHARE_RECIPIENTS
                    .find(tx.executor(), &parent, &recipient.to_string())
                    .await?
                    .ok_or(ShareError::RecipientNotFound)?;
                if let Some(outbox) = row.outbox_id.as_deref().and_then(|id| id.parse().ok()) {
                    self.email.cancel_in_tx(tx, outbox).await?;
                }
                if !SHARE_RECIPIENTS
                    .delete(tx.executor(), &parent, &row.id)
                    .await?
                {
                    return Err(ShareError::RecipientNotFound);
                }
                let event = self.event(caller, actions::share_recipients_changed(0, 1, 0), id, now);
                self.audit.record_in_tx(tx, &event).await?;
                Ok::<_, ShareError>(())
            })
            .await
    }

    /// Mails one recipient again, at most once per cooldown and within the
    /// owner's hourly budget.
    pub async fn notify_recipient(
        &self,
        caller: &ShareCaller,
        id: ShareId,
        recipient: ShareRecipientId,
    ) -> Result<ShareRecipientView, ShareError> {
        let now = self.now()?;
        self.pools
            .write_tx(self.clock.as_ref(), "shares.notify_recipient", async |tx| {
                let record = repo::find_owned(tx.executor(), caller.owner, id)
                    .await?
                    .ok_or(ShareError::NotFound)?;
                let parent = id.to_string();
                let row = SHARE_RECIPIENTS
                    .find(tx.executor(), &parent, &recipient.to_string())
                    .await?
                    .ok_or(ShareError::RecipientNotFound)?;
                ensure_mailable(&record, now)?;
                let settings = self.settings.load();
                if !link_mail::enabled(&settings) {
                    return Err(ShareError::MailDisabled);
                }
                let smtp = settings.smtp.is_available();
                let email = Email::parse(&row.email)
                    .map_err(|_| ShareError::RepositoryInvariant { column: "email" })?;
                if smtp {
                    let cooling = address_cooldown(tx.executor(), caller.owner, &email, now);
                    if let Some(limit) = cooling.await? {
                        return Err(ShareError::MailLimited(limit));
                    }
                    let cap = settings.public_links.link_mail_instance_hourly_limit;
                    if let Some(limit) =
                        hourly_room(tx.executor(), caller.owner, now, 1, cap).await?
                    {
                        return Err(ShareError::MailLimited(limit));
                    }
                }
                let params = self.mail_params(tx, caller.owner, &record).await?;
                let mail = LinkMail {
                    owner: caller.owner,
                    params: &params,
                    smtp,
                    now,
                };
                let mailed = SHARE_RECIPIENTS
                    .send(&self.email, tx, &mail, &row.id, email)
                    .await?;
                let event = self.event(
                    caller,
                    actions::share_recipients_changed(0, 0, u64::from(mailed)),
                    id,
                    now,
                );
                self.audit.record_in_tx(tx, &event).await?;
                SHARE_RECIPIENTS
                    .find(tx.executor(), &parent, &row.id)
                    .await?
                    .map(ShareRecipientView::from)
                    .ok_or(ShareError::RecipientNotFound)
            })
            .await
    }

    /// Stores the addresses not yet on the share and, with `notify`, mails
    /// them. Returns how many were added and how many mails were queued.
    #[expect(
        clippy::too_many_arguments,
        reason = "the transaction, the share and the request parts travel together"
    )]
    async fn add_recipients_in_tx(
        &self,
        tx: &mut WriteTx<'_>,
        owner: UserId,
        id: ShareId,
        emails: &[Email],
        notify: bool,
        field: &'static str,
        now: Timestamp,
    ) -> Result<(u64, u64), ShareError> {
        if emails.is_empty() {
            return Ok((0, 0));
        }
        let settings = self.settings.load();
        if notify && !link_mail::enabled(&settings) {
            return Err(ShareError::MailDisabled);
        }
        let parent = id.to_string();
        let existing = SHARE_RECIPIENTS.list(tx.executor(), &parent).await?;
        let fresh: Vec<&Email> = emails
            .iter()
            .filter(|email| {
                !existing
                    .iter()
                    .any(|row| row.email_normalized == email.normalized())
            })
            .collect();
        if existing.len() + fresh.len() > MAX_LINK_ADDRESSES {
            return Err(ShareError::invalid(&[field]));
        }
        if fresh.is_empty() {
            return Ok((0, 0));
        }
        let smtp = notify && settings.smtp.is_available();
        let params = if notify {
            let record = repo::find_owned(tx.executor(), owner, id)
                .await?
                .ok_or(ShareError::NotFound)?;
            ensure_mailable(&record, now)?;
            if smtp {
                let cap = settings.public_links.link_mail_instance_hourly_limit;
                if let Some(limit) =
                    hourly_room(tx.executor(), owner, now, fresh.len(), cap).await?
                {
                    return Err(ShareError::MailLimited(limit));
                }
            }
            Some(self.mail_params(tx, owner, &record).await?)
        } else {
            None
        };
        let (mut added, mut mailed) = (0_u64, 0_u64);
        for email in fresh {
            let row = ShareRecipientId::generate(self.clock.as_ref()).to_string();
            if !SHARE_RECIPIENTS
                .insert(tx.executor(), &row, &parent, email, now)
                .await?
            {
                continue;
            }
            added += 1;
            if let Some(params) = &params {
                let mail = LinkMail {
                    owner,
                    params,
                    smtp,
                    now,
                };
                if SHARE_RECIPIENTS
                    .send(&self.email, tx, &mail, &row, email.clone())
                    .await?
                {
                    mailed += 1;
                }
            }
        }
        Ok((added, mailed))
    }

    /// The mail every recipient of this share receives. It names the share,
    /// its files and whether a password is needed, never the password.
    async fn mail_params(
        &self,
        tx: &mut WriteTx<'_>,
        owner: UserId,
        record: &ShareRecord,
    ) -> Result<MailParams, ShareError> {
        let sender = sender_name(tx.executor(), owner).await?;
        let items = repo::items(tx.executor(), owner, record.id).await?;
        let names = items
            .iter()
            .take(MAX_FILE_NAMES)
            .map(|item| item.name.as_str());
        Ok(MailParams::ShareRecipientNotify {
            sender_name: DisplayText::new(&sender),
            share_name: DisplayText::new(record.name.as_deref().unwrap_or(&record.alias)),
            share_alias: DisplayText::new(&record.alias),
            file_names: FileNames::new(names),
            password_protected: record.password_protected,
        })
    }

    /// Mails still queued for a share that is going away are not sent.
    async fn cancel_queued_mail(
        &self,
        tx: &mut WriteTx<'_>,
        id: ShareId,
    ) -> Result<(), ShareError> {
        let queued = SHARE_RECIPIENTS
            .outbox_ids(tx.executor(), &id.to_string())
            .await?;
        for outbox in queued {
            self.email.cancel_in_tx(tx, outbox).await?;
        }
        Ok(())
    }

    /// `expires_at` is `Some(None)` when the caller asks for no expiry and
    /// `None` when the expiry is not being set at all.
    fn check_expiry(
        &self,
        expires_at: Option<Option<Timestamp>>,
        now: Timestamp,
    ) -> Result<(), ShareError> {
        let Some(expires_at) = expires_at else {
            return Ok(());
        };
        let cap = self
            .settings
            .load()
            .public_links
            .max_public_link_lifetime_days;
        match (expires_at, cap) {
            (Some(at), _) if at <= now => Err(ShareError::invalid(&["expiresAt"])),
            (None, Some(_)) => Err(ShareError::LifetimeExceeded),
            (Some(at), Some(days)) => {
                let limit = now
                    .get()
                    .checked_add(Duration::days(i64::from(days)))
                    .and_then(|limit| Timestamp::try_from(limit).ok())
                    .unwrap_or(Timestamp::MAX);
                if at > limit {
                    Err(ShareError::LifetimeExceeded)
                } else {
                    Ok(())
                }
            }
            (_, None) => Ok(()),
        }
    }

    async fn add_items_in_tx(
        &self,
        tx: &mut WriteTx<'_>,
        owner: UserId,
        share: ShareId,
        items: &ItemSelection,
        now: Timestamp,
    ) -> Result<u64, ShareError> {
        let mut added = 0_u64;
        for file in &items.files {
            match repo::file_hidden(tx.executor(), owner, *file).await? {
                None => return Err(ShareError::FileNotFound),
                Some(true) => return Err(ShareError::FolderDeleting),
                Some(false) => {}
            }
            let item_id = ShareItemId::generate(self.clock.as_ref());
            if repo::insert_item(tx.executor(), item_id, share, &NewItem::File(*file), now).await? {
                added += 1;
            }
        }
        for folder in &items.folders {
            resolve_writable_folder(&mut *tx.executor(), owner, *folder)
                .await
                .map_err(|error| match error {
                    FolderError::NotFound => ShareError::FolderNotFound,
                    FolderError::Deleting => ShareError::FolderDeleting,
                    FolderError::Db(error) => ShareError::Db(error),
                    _ => ShareError::RepositoryInvariant { column: "folders" },
                })?;
            let item_id = ShareItemId::generate(self.clock.as_ref());
            if repo::insert_item(
                tx.executor(),
                item_id,
                share,
                &NewItem::Folder(*folder),
                now,
            )
            .await?
            {
                added += 1;
            }
        }
        if repo::count_items(tx.executor(), share).await? > MAX_ITEMS as u64 {
            return Err(ShareError::TooManyItems);
        }
        Ok(added)
    }

    async fn detail_in_tx(
        &self,
        connection: &mut SqliteConnection,
        owner: UserId,
        id: ShareId,
        now: Timestamp,
    ) -> Result<ShareDetail, ShareError> {
        let record = repo::find_owned(&mut *connection, owner, id)
            .await?
            .ok_or(ShareError::NotFound)?;
        let items = repo::items(&mut *connection, owner, id).await?;
        let recipients = SHARE_RECIPIENTS
            .list(&mut *connection, &id.to_string())
            .await?;
        Ok(detail_of(record, items, recipients, now))
    }

    fn event(
        &self,
        caller: &ShareCaller,
        spec: actions::ActionSpec,
        id: ShareId,
        now: Timestamp,
    ) -> AuditEvent {
        AuditEvent::new(spec, caller.actor(), Outcome::Success, now)
            .with_target(Target::new(TargetType::Share).id(&id.to_string()))
            .with_client(caller.client.clone())
    }
}

fn detail_of(
    record: ShareRecord,
    items: Vec<super::model::ShareItemRecord>,
    recipients: Vec<crate::features::email::link_mail::AddressRow>,
    now: Timestamp,
) -> ShareDetail {
    ShareDetail {
        share: ShareSummary::new(record, now),
        items: items.into_iter().map(ShareItem::from).collect(),
        recipients: recipients
            .into_iter()
            .map(ShareRecipientView::from)
            .collect(),
    }
}

/// Mail goes out only for a link a visitor can open right now.
fn ensure_mailable(record: &ShareRecord, now: Timestamp) -> Result<(), ShareError> {
    match record.state(now) {
        ShareState::Active => Ok(()),
        state => Err(ShareError::NotAvailable { state }),
    }
}

fn cursor_key(record: &ShareRecord, field: &'static SortField) -> CursorKey {
    let value = match field.name() {
        "updatedAt" => record.updated_at.to_string(),
        _ => record.created_at.to_string(),
    };
    CursorKey::new(SortValue::Text(value), record.id)
}

async fn choose_alias(
    connection: &mut SqliteConnection,
    requested: Option<&Alias>,
) -> Result<Alias, ShareError> {
    if let Some(alias) = requested {
        if repo::alias_taken(&mut *connection, alias.as_str()).await? {
            return Err(ShareError::AliasTaken);
        }
        return Ok(alias.clone());
    }
    for _ in 0..ALIAS_ATTEMPTS {
        let alias = Alias::generate().map_err(|_| ShareError::Crypto)?;
        if !alias.is_reserved() && !repo::alias_taken(&mut *connection, alias.as_str()).await? {
            return Ok(alias);
        }
    }
    Err(ShareError::AliasTaken)
}

fn public_id() -> Result<String, ShareError> {
    let mut id = String::with_capacity(PUBLIC_ID_LEN);
    let mut entropy = [0_u8; 32];
    while id.len() < PUBLIC_ID_LEN {
        getrandom::fill(&mut entropy).map_err(|_| ShareError::Crypto)?;
        id.extend(
            entropy
                .iter()
                .filter(|&&byte| byte < PUBLIC_ID_UNBIASED_LIMIT)
                .map(|&byte| char::from(PUBLIC_ID_ALPHABET[usize::from(byte) % 36]))
                .take(PUBLIC_ID_LEN - id.len()),
        );
    }
    Ok(id)
}

async fn hash(password: String) -> Result<Secret<String>, ShareError> {
    tokio::task::spawn_blocking(move || hash_password(password.as_bytes()))
        .await
        .map_err(|_| ShareError::Crypto)?
        .map_err(ShareError::from)
}

#[cfg(test)]
mod tests {
    use super::public_id;
    use super::PUBLIC_ID_LEN;

    #[test]
    fn unit_share_public_id_shape_and_uniqueness() {
        let first = public_id().unwrap();
        let second = public_id().unwrap();
        assert_eq!(first.len(), PUBLIC_ID_LEN);
        assert!(first
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()));
        assert_ne!(first, second);
    }
}
