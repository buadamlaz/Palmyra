use std::collections::HashMap;
use std::sync::Arc;

use http::{HeaderMap, StatusCode};
use sqlx::SqliteConnection;
use time::Duration;
use utoipa::openapi::path::Parameter;

use crate::domain::alias::Alias;
use crate::domain::bytes::ByteSize;
use crate::domain::clock::Clock;
use crate::domain::email::Email;
use crate::domain::relative_path::DirectoryPath;
use crate::domain::secret::Secret;
use crate::domain::time::Timestamp;
use crate::features::audit::actions::{self, ReverseShareFacts};
use crate::features::audit::model::{
    Actor, AuditEvent, ClientMetadata, Outcome, Target, TargetType,
};
use crate::features::audit::service::AuditService;
use crate::features::downloads::archive::{ArchivePlan, ArchiveSource, PlanError, PreparedArchive};
use crate::features::downloads::zip::{sanitize_segment, NodeId};
use crate::features::downloads::{Delivery, DownloadError, DownloadRequest, DownloadService};
use crate::features::email::link_mail::{
    self, address_cooldown, hourly_room, sender_name, LinkMail, MAX_LINK_ADDRESSES,
    REVERSE_SHARE_INVITES,
};
use crate::features::email::model::{DisplayText, MailParams};
use crate::features::email::EmailService;
use crate::features::files::naming_insert::{Attempt, NameAttempts, NameNamespace};
use crate::features::files::FileId;
use crate::features::folders::{
    ensure_child_in_tx, resolve_writable_folder, FolderError, FolderId,
};
use crate::features::quota::service::{decrement_used, QuotaService};
use crate::features::settings::SettingsHandle;
use crate::features::transfers::cancel::{close_live_session, Closing};
use crate::features::transfers::model::TransferSessionId;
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
use crate::storage::lifecycle::{tombstone, DeletionReason};

use super::error::{LinkLimit, ReverseShareError};
use super::intake::ensure_open;
use super::model::{
    check_password, MovedFileView, MovedFilesView, NewReverseShare, ReceivedFileId,
    ReceivedFileView, ReverseShareChange, ReverseShareId, ReverseShareInviteId,
    ReverseShareInviteView, ReverseShareRecord, ReverseShareView, DELETE_BATCH, PUBLIC_ID_LEN,
};
use super::reaper::remove_link_batch;
use super::repo::{self, InsertReverseShare, StoredReverseShare};

static SORT_FIELDS: [SortField; 2] = [
    SortField::new("createdAt", "rs.created_at", SortKeyKind::Text),
    SortField::new("updatedAt", "rs.updated_at", SortKeyKind::Text),
];
static SORT: SortAllowlist = SortAllowlist::new(&SORT_FIELDS, 0, SortDirection::Desc);

const ALIAS_ATTEMPTS: usize = 8;
const PUBLIC_ID_ALPHABET: &[u8; 36] = b"abcdefghijklmnopqrstuvwxyz0123456789";
const PUBLIC_ID_UNBIASED_LIMIT: u8 = 252;

/// Who is acting, for the audit trail.
#[derive(Debug, Clone)]
pub struct ReverseShareCaller {
    pub owner: UserId,
    pub username: String,
    pub client: ClientMetadata,
}

impl ReverseShareCaller {
    fn actor(&self) -> Actor {
        Actor::user(&self.owner.to_string(), &self.username)
    }
}

pub struct ListQuery {
    page: PageRequest,
}

/// A received-file archive ready to stream.
pub struct ReceivedArchive {
    pub filename: String,
    pub prepared: PreparedArchive,
}

#[derive(Clone)]
pub struct ReverseShareService {
    pools: DbPools,
    clock: Arc<dyn Clock>,
    keys: Arc<KeyRing>,
    settings: SettingsHandle,
    audit: AuditService,
    idempotency: IdempotencyService,
    downloads: DownloadService,
    quota: QuotaService,
    zip_max_entries: u32,
    email: EmailService,
}

pub struct ReverseShareServiceParts {
    pub pools: DbPools,
    pub clock: Arc<dyn Clock>,
    pub keys: Arc<KeyRing>,
    pub settings: SettingsHandle,
    pub audit: AuditService,
    pub downloads: DownloadService,
    pub zip_max_entries: u32,
    pub email: EmailService,
}

impl ReverseShareService {
    pub fn new(parts: ReverseShareServiceParts) -> Self {
        let idempotency = IdempotencyService::new(
            parts.pools.clone(),
            Arc::clone(&parts.clock),
            Arc::clone(&parts.keys),
        );
        let quota = QuotaService::new(parts.settings.clone(), Arc::clone(&parts.clock));
        Self {
            pools: parts.pools,
            clock: parts.clock,
            keys: parts.keys,
            settings: parts.settings,
            audit: parts.audit,
            idempotency,
            downloads: parts.downloads,
            quota,
            zip_max_entries: parts.zip_max_entries,
            email: parts.email,
        }
    }

    pub const fn idempotency(&self) -> &IdempotencyService {
        &self.idempotency
    }

    pub fn list_parameters() -> Vec<Parameter> {
        vec![SORT.parameter(), cursor_parameter(), limit_parameter()]
    }

    pub fn list_query(&self, raw_query: Option<&str>) -> Result<ListQuery, ApiError> {
        let params = QueryParams::parse(raw_query);
        let page = PageRequest::from_query(&params, &SORT, self.keys.as_ref())?;
        Ok(ListQuery { page })
    }

    fn now(&self) -> Result<Timestamp, ReverseShareError> {
        Ok(Timestamp::try_from(self.clock.now())?)
    }

    pub async fn list(
        &self,
        owner: UserId,
        query: ListQuery,
    ) -> Result<Page<ReverseShareView>, ReverseShareError> {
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
                .map(|record| ReverseShareView::new(record, now))
                .collect(),
            next_cursor: page.next_cursor,
            total_count: page.total_count,
        })
    }

    pub async fn detail(
        &self,
        owner: UserId,
        id: ReverseShareId,
    ) -> Result<ReverseShareView, ReverseShareError> {
        let now = self.now()?;
        let record = repo::find_owned(self.pools.reader().executor(), owner, id)
            .await?
            .ok_or(ReverseShareError::NotFound)?;
        Ok(ReverseShareView::new(record, now))
    }

    pub async fn create(
        &self,
        caller: &ReverseShareCaller,
        new: NewReverseShare,
        claim: &Claim,
    ) -> Result<ReverseShareView, ReverseShareError> {
        let now = self.now()?;
        let (defaults, default_total) = {
            let settings = self.settings.load();
            (
                settings.documented,
                settings.public_links.reverse_share_default_max_total_bytes,
            )
        };
        // The administrator's value only prefills: an explicit `null` keeps
        // the link unlimited.
        let max_total_bytes = new
            .max_total_bytes
            .unwrap_or_else(|| default_total.map(ByteSize::to_i64));
        let expires_at = match new.expires_at {
            Some(at) => Some(at),
            None => defaults
                .reverse_share_expiration_days
                .map(|days| days_after(now, days)),
        };
        self.check_expiry(Some(expires_at), now)?;
        let max_files = if new.max_files_given {
            new.max_files
        } else {
            defaults.reverse_share_max_file_count.map(i64::from)
        };
        let max_file_size_bytes = if new.max_file_size_given {
            new.max_file_size_bytes
        } else {
            defaults
                .reverse_share_max_file_size_bytes
                .map(ByteSize::to_i64)
        };
        let password_hash = match &new.password {
            Some(password) => {
                check_password(password, self.link_password_min())?;
                Some(hash(password.clone()).await?)
            }
            None => None,
        };
        let public_id = public_id()?;
        let id = ReverseShareId::generate(self.clock.as_ref());
        self.pools
            .write_tx(self.clock.as_ref(), "reverse_shares.create", async |tx| {
                let alias = choose_alias(tx.executor(), new.alias.as_ref()).await?;
                repo::insert(
                    tx.executor(),
                    &InsertReverseShare {
                        id,
                        owner: caller.owner,
                        public_id: &public_id,
                        alias: alias.as_str(),
                        stored: StoredReverseShare {
                            name: new.name.as_deref(),
                            description: new.description.as_deref(),
                            expires_at,
                            max_files,
                            max_file_size_bytes,
                            max_total_bytes,
                            allowed_extensions: new.allowed_extensions.as_deref(),
                            name_field: new
                                .name_field
                                .unwrap_or_else(|| defaults.reverse_share_name_field.into()),
                            email_field: new
                                .email_field
                                .unwrap_or_else(|| defaults.reverse_share_email_field.into()),
                            description_field: new
                                .description_field
                                .unwrap_or_else(|| defaults.reverse_share_description_field.into()),
                            layout: new.layout,
                            notify_owner: new
                                .notify_owner
                                .unwrap_or(defaults.reverse_share_owner_notification),
                            is_active: new.is_active,
                        },
                        password_hash: password_hash
                            .as_ref()
                            .map(|hash| hash.expose_secret().as_str()),
                        at: now,
                    },
                )
                .await?;
                let view = self
                    .view_in_tx(tx.executor(), caller.owner, id, now)
                    .await?;
                let event = self.event(
                    caller,
                    actions::reverse_share_created(&ReverseShareFacts {
                        password: view.password_protected,
                        expires: view.expires_at.is_some(),
                        max_files: view.max_files,
                        max_file_size_bytes: view.max_file_size_bytes,
                        extensions: view.allowed_extensions.as_ref().map_or(0, Vec::len),
                    }),
                    TargetType::ReverseShare,
                    &id.to_string(),
                    now,
                );
                self.audit.record_in_tx(tx, &event).await?;
                let body = serde_json::to_value(&view)
                    .map_err(|_| ReverseShareError::RepositoryInvariant { column: "response" })?;
                self.idempotency
                    .complete(tx, claim, &ReplayEnvelope::new(StatusCode::CREATED, body))
                    .await?;
                Ok::<_, ReverseShareError>(view)
            })
            .await
    }

    pub async fn update(
        &self,
        caller: &ReverseShareCaller,
        id: ReverseShareId,
        change: ReverseShareChange,
    ) -> Result<ReverseShareView, ReverseShareError> {
        let now = self.now()?;
        if let Some(expires_at) = change.expires_at {
            self.check_expiry(Some(expires_at), now)?;
        }
        self.pools
            .write_tx(self.clock.as_ref(), "reverse_shares.update", async |tx| {
                let current = repo::find_owned(tx.executor(), caller.owner, id)
                    .await?
                    .ok_or(ReverseShareError::NotFound)?;
                let alias = match &change.alias {
                    Some(alias) if alias.as_str() != current.alias => {
                        if repo::alias_taken(tx.executor(), alias.as_str()).await? {
                            return Err(ReverseShareError::AliasTaken);
                        }
                        alias.as_str().to_owned()
                    }
                    _ => current.alias.clone(),
                };
                let alias_changed = alias != current.alias;
                let extensions = change
                    .allowed_extensions
                    .clone()
                    .unwrap_or_else(|| current.allowed_extensions.clone());
                let stored = StoredReverseShare {
                    name: change
                        .name
                        .as_ref()
                        .map_or(current.name.as_deref(), Option::as_deref),
                    description: change
                        .description
                        .as_ref()
                        .map_or(current.description.as_deref(), Option::as_deref),
                    expires_at: change.expires_at.unwrap_or(current.expires_at),
                    max_files: change.max_files.unwrap_or(current.max_files),
                    max_file_size_bytes: change
                        .max_file_size_bytes
                        .unwrap_or(current.max_file_size_bytes),
                    max_total_bytes: change.max_total_bytes.unwrap_or(current.max_total_bytes),
                    allowed_extensions: extensions.as_deref(),
                    name_field: change.name_field.unwrap_or(current.name_field),
                    email_field: change.email_field.unwrap_or(current.email_field),
                    description_field: change
                        .description_field
                        .unwrap_or(current.description_field),
                    layout: change.layout.unwrap_or(current.layout),
                    notify_owner: change.notify_owner.unwrap_or(current.notify_owner),
                    is_active: change.is_active.unwrap_or(current.is_active),
                };
                repo::update(tx.executor(), caller.owner, id, &stored, &alias, now).await?;
                let ends_sessions = alias_changed || change.is_active == Some(false);
                let invalidated = if ends_sessions {
                    repo::invalidate_sessions(tx.executor(), id, now).await?
                } else {
                    0
                };
                let view = self
                    .view_in_tx(tx.executor(), caller.owner, id, now)
                    .await?;
                let event = self.event(
                    caller,
                    actions::reverse_share_updated(&change.fields(), alias_changed, invalidated),
                    TargetType::ReverseShare,
                    &id.to_string(),
                    now,
                );
                self.audit.record_in_tx(tx, &event).await?;
                Ok::<_, ReverseShareError>(view)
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
        caller: &ReverseShareCaller,
        id: ReverseShareId,
        password: Option<String>,
    ) -> Result<ReverseShareView, ReverseShareError> {
        let now = self.now()?;
        let password_hash = match password {
            Some(password) => {
                check_password(&password, self.link_password_min())?;
                Some(hash(password).await?)
            }
            None => None,
        };
        self.pools
            .write_tx(self.clock.as_ref(), "reverse_shares.password", async |tx| {
                let changed = repo::set_password(
                    tx.executor(),
                    caller.owner,
                    id,
                    password_hash
                        .as_ref()
                        .map(|hash| hash.expose_secret().as_str()),
                    now,
                )
                .await?;
                if !changed
                    || repo::find_owned(tx.executor(), caller.owner, id)
                        .await?
                        .is_none()
                {
                    return Err(ReverseShareError::NotFound);
                }
                let invalidated = repo::invalidate_sessions(tx.executor(), id, now).await?;
                let view = self
                    .view_in_tx(tx.executor(), caller.owner, id, now)
                    .await?;
                let event = self.event(
                    caller,
                    actions::reverse_share_password_changed(password_hash.is_some(), invalidated),
                    TargetType::ReverseShare,
                    &id.to_string(),
                    now,
                );
                self.audit.record_in_tx(tx, &event).await?;
                Ok::<_, ReverseShareError>(view)
            })
            .await
    }

    pub async fn invites(
        &self,
        owner: UserId,
        id: ReverseShareId,
    ) -> Result<Vec<ReverseShareInviteView>, ReverseShareError> {
        let reader = self.pools.reader().executor();
        repo::find_owned(reader, owner, id)
            .await?
            .ok_or(ReverseShareError::NotFound)?;
        let rows = REVERSE_SHARE_INVITES.list(reader, &id.to_string()).await?;
        Ok(rows.into_iter().map(ReverseShareInviteView::from).collect())
    }

    /// Stores and mails new addresses; an address already invited is mailed
    /// again only once its cooldown has passed, otherwise left alone.
    pub async fn invite(
        &self,
        caller: &ReverseShareCaller,
        id: ReverseShareId,
        emails: Vec<Email>,
    ) -> Result<Vec<ReverseShareInviteView>, ReverseShareError> {
        let now = self.now()?;
        self.pools
            .write_tx(self.clock.as_ref(), "reverse_shares.invite", async |tx| {
                let record = repo::find_owned(tx.executor(), caller.owner, id)
                    .await?
                    .ok_or(ReverseShareError::NotFound)?;
                ensure_mailable(&record, now)?;
                let settings = self.settings.load();
                if !link_mail::enabled(&settings) {
                    return Err(link_mail_disabled());
                }
                let parent = id.to_string();
                let existing = REVERSE_SHARE_INVITES.list(tx.executor(), &parent).await?;
                let mut fresh: Vec<&Email> = Vec::new();
                let mut again: Vec<(String, String)> = Vec::new();
                for email in &emails {
                    match existing
                        .iter()
                        .find(|row| row.email_normalized == email.normalized())
                    {
                        None => fresh.push(email),
                        // Mailed again only once the owner's cooldown for
                        // the address has passed, otherwise left alone.
                        Some(row) => {
                            if address_cooldown(tx.executor(), caller.owner, email, now)
                                .await?
                                .is_none()
                            {
                                again.push((row.id.clone(), row.email.clone()));
                            }
                        }
                    }
                }
                if existing.len() + fresh.len() > MAX_LINK_ADDRESSES {
                    return Err(ReverseShareError::invalid(&["emails"]));
                }
                let needed = fresh.len() + again.len();
                if needed == 0 {
                    return Ok(existing
                        .into_iter()
                        .map(ReverseShareInviteView::from)
                        .collect());
                }
                let smtp = settings.smtp.is_available();
                if smtp {
                    let cap = settings.public_links.link_mail_instance_hourly_limit;
                    if let Some(limit) =
                        hourly_room(tx.executor(), caller.owner, now, needed, cap).await?
                    {
                        return Err(ReverseShareError::MailLimited(limit));
                    }
                }
                let params = self.invite_params(tx, caller.owner, &record).await?;
                let mail = LinkMail {
                    owner: caller.owner,
                    params: &params,
                    smtp,
                    now,
                };
                let (mut added, mut mailed) = (0_u64, 0_u64);
                for email in fresh {
                    let row = ReverseShareInviteId::generate(self.clock.as_ref()).to_string();
                    if !REVERSE_SHARE_INVITES
                        .insert(tx.executor(), &row, &parent, email, now)
                        .await?
                    {
                        continue;
                    }
                    added += 1;
                    if REVERSE_SHARE_INVITES
                        .send(&self.email, tx, &mail, &row, email.clone())
                        .await?
                    {
                        mailed += 1;
                    }
                }
                for (row, stored) in again {
                    let email = Email::parse(&stored)
                        .map_err(|_| ReverseShareError::RepositoryInvariant { column: "email" })?;
                    if REVERSE_SHARE_INVITES
                        .send(&self.email, tx, &mail, &row, email)
                        .await?
                    {
                        mailed += 1;
                    }
                }
                let event = self.event(
                    caller,
                    actions::reverse_share_invites_changed(added, 0, mailed),
                    TargetType::ReverseShare,
                    &parent,
                    now,
                );
                self.audit.record_in_tx(tx, &event).await?;
                let rows = REVERSE_SHARE_INVITES.list(tx.executor(), &parent).await?;
                Ok(rows.into_iter().map(ReverseShareInviteView::from).collect())
            })
            .await
    }

    pub async fn resend_invite(
        &self,
        caller: &ReverseShareCaller,
        id: ReverseShareId,
        invite: ReverseShareInviteId,
    ) -> Result<ReverseShareInviteView, ReverseShareError> {
        let now = self.now()?;
        self.pools
            .write_tx(
                self.clock.as_ref(),
                "reverse_shares.resend_invite",
                async |tx| {
                    let record = repo::find_owned(tx.executor(), caller.owner, id)
                        .await?
                        .ok_or(ReverseShareError::NotFound)?;
                    let parent = id.to_string();
                    let row = REVERSE_SHARE_INVITES
                        .find(tx.executor(), &parent, &invite.to_string())
                        .await?
                        .ok_or(ReverseShareError::InviteNotFound)?;
                    ensure_mailable(&record, now)?;
                    let settings = self.settings.load();
                    if !link_mail::enabled(&settings) {
                        return Err(link_mail_disabled());
                    }
                    let smtp = settings.smtp.is_available();
                    let email = Email::parse(&row.email)
                        .map_err(|_| ReverseShareError::RepositoryInvariant { column: "email" })?;
                    if smtp {
                        let cooling = address_cooldown(tx.executor(), caller.owner, &email, now);
                        if let Some(limit) = cooling.await? {
                            return Err(ReverseShareError::MailLimited(limit));
                        }
                        let cap = settings.public_links.link_mail_instance_hourly_limit;
                        if let Some(limit) =
                            hourly_room(tx.executor(), caller.owner, now, 1, cap).await?
                        {
                            return Err(ReverseShareError::MailLimited(limit));
                        }
                    }
                    let params = self.invite_params(tx, caller.owner, &record).await?;
                    let mail = LinkMail {
                        owner: caller.owner,
                        params: &params,
                        smtp,
                        now,
                    };
                    let mailed = REVERSE_SHARE_INVITES
                        .send(&self.email, tx, &mail, &row.id, email)
                        .await?;
                    let event = self.event(
                        caller,
                        actions::reverse_share_invites_changed(0, 0, u64::from(mailed)),
                        TargetType::ReverseShare,
                        &parent,
                        now,
                    );
                    self.audit.record_in_tx(tx, &event).await?;
                    REVERSE_SHARE_INVITES
                        .find(tx.executor(), &parent, &row.id)
                        .await?
                        .map(ReverseShareInviteView::from)
                        .ok_or(ReverseShareError::InviteNotFound)
                },
            )
            .await
    }

    pub async fn delete_invite(
        &self,
        caller: &ReverseShareCaller,
        id: ReverseShareId,
        invite: ReverseShareInviteId,
    ) -> Result<(), ReverseShareError> {
        let now = self.now()?;
        self.pools
            .write_tx(
                self.clock.as_ref(),
                "reverse_shares.delete_invite",
                async |tx| {
                    repo::find_owned(tx.executor(), caller.owner, id)
                        .await?
                        .ok_or(ReverseShareError::NotFound)?;
                    let parent = id.to_string();
                    let row = REVERSE_SHARE_INVITES
                        .find(tx.executor(), &parent, &invite.to_string())
                        .await?
                        .ok_or(ReverseShareError::InviteNotFound)?;
                    if let Some(outbox) = row.outbox_id.as_deref().and_then(|id| id.parse().ok()) {
                        self.email.cancel_in_tx(tx, outbox).await?;
                    }
                    if !REVERSE_SHARE_INVITES
                        .delete(tx.executor(), &parent, &row.id)
                        .await?
                    {
                        return Err(ReverseShareError::InviteNotFound);
                    }
                    let event = self.event(
                        caller,
                        actions::reverse_share_invites_changed(0, 1, 0),
                        TargetType::ReverseShare,
                        &parent,
                        now,
                    );
                    self.audit.record_in_tx(tx, &event).await?;
                    Ok::<_, ReverseShareError>(())
                },
            )
            .await
    }

    /// The invitation every address of this link receives: who asks, for
    /// which link, until when, and whether a password is needed. Never the
    /// password itself.
    async fn invite_params(
        &self,
        tx: &mut WriteTx<'_>,
        owner: UserId,
        record: &ReverseShareRecord,
    ) -> Result<MailParams, ReverseShareError> {
        let sender = sender_name(tx.executor(), owner).await?;
        Ok(MailParams::ReverseShareInvite {
            sender_name: DisplayText::new(&sender),
            link_name: DisplayText::new(record.name.as_deref().unwrap_or(&record.alias)),
            link_alias: DisplayText::new(&record.alias),
            password_protected: record.password_hash.is_some(),
            expires_at: record
                .expires_at
                .map(|at| DisplayText::new(&at.to_string())),
        })
    }

    /// Hides the link and frees its alias at once, ends its upload sessions
    /// and transfers (giving their quota holds back), then removes its
    /// received files in batches. The link row itself is purged when no
    /// transfer history refers to it any more; until then the transfer
    /// reaper retries the purge. A delete that was interrupted is resumed by
    /// deleting again.
    pub async fn delete(
        &self,
        caller: &ReverseShareCaller,
        id: ReverseShareId,
    ) -> Result<(), ReverseShareError> {
        let now = self.now()?;
        let live = self
            .pools
            .write_tx(
                self.clock.as_ref(),
                "reverse_shares.delete_begin",
                async |tx| {
                    if !repo::mark_deleting(tx.executor(), caller.owner, id, now).await? {
                        return Err(ReverseShareError::NotFound);
                    }
                    // Invitations to a link that is going away are dropped
                    // at once, with any mail still queued.
                    let parent = id.to_string();
                    for outbox in REVERSE_SHARE_INVITES
                        .outbox_ids(tx.executor(), &parent)
                        .await?
                    {
                        self.email.cancel_in_tx(tx, outbox).await?;
                    }
                    REVERSE_SHARE_INVITES
                        .delete_all(tx.executor(), &parent)
                        .await?;
                    repo::invalidate_sessions(tx.executor(), id, now).await?;
                    repo::live_transfer_sessions(tx.executor(), id).await
                },
            )
            .await?;
        for session in &live {
            // Every live transfer ends now: its items are canceled, staged
            // bytes are released for cleanup and its quota hold is settled.
            let Ok(session) = session.parse::<TransferSessionId>() else {
                continue;
            };
            self.pools
                .write_tx(
                    self.clock.as_ref(),
                    "reverse_shares.delete_cancel",
                    async |tx| {
                        close_live_session(
                            tx,
                            self.clock.as_ref(),
                            &self.quota,
                            session,
                            Closing::Withdrawn,
                            now,
                        )
                        .await?;
                        Ok::<_, ReverseShareError>(())
                    },
                )
                .await?;
        }
        let mut files = 0_u64;
        let mut bytes = 0_u64;
        loop {
            let removed = self
                .pools
                .write_tx(
                    self.clock.as_ref(),
                    "reverse_shares.delete_files",
                    async |tx| remove_link_batch(tx, self.clock.as_ref(), caller.owner, id).await,
                )
                .await?;
            files += removed.0;
            bytes += removed.1;
            if removed.0 < DELETE_BATCH as u64 {
                break;
            }
        }
        self.pools
            .write_tx(
                self.clock.as_ref(),
                "reverse_shares.delete_finish",
                async |tx| {
                    let purged =
                        repo::purge_if_unreferenced(tx.executor(), caller.owner, id).await?;
                    let event = self.event(
                        caller,
                        actions::reverse_share_deleted(files, bytes, purged),
                        TargetType::ReverseShare,
                        &id.to_string(),
                        now,
                    );
                    self.audit.record_in_tx(tx, &event).await?;
                    Ok::<_, ReverseShareError>(())
                },
            )
            .await
    }

    pub async fn files(
        &self,
        owner: UserId,
        id: ReverseShareId,
    ) -> Result<Vec<ReceivedFileView>, ReverseShareError> {
        let now = self.now()?;
        let reader = self.pools.reader().executor();
        repo::find_owned(reader, owner, id)
            .await?
            .ok_or(ReverseShareError::NotFound)?;
        let records = repo::list_received(reader, owner, id, now).await?;
        Ok(records.into_iter().map(ReceivedFileView::from).collect())
    }

    pub async fn archive(
        &self,
        owner: UserId,
        id: ReverseShareId,
    ) -> Result<ReceivedArchive, ReverseShareError> {
        let reader = self.pools.reader().executor();
        let record = repo::find_owned(reader, owner, id)
            .await?
            .ok_or(ReverseShareError::NotFound)?;
        let limit = i64::from(self.zip_max_entries).saturating_add(1);
        let entries = repo::archive_entries(reader, owner, id, limit, self.now()?).await?;
        if entries.is_empty() {
            return Err(ReverseShareError::ReceivedNotFound);
        }
        let mut plan = ArchivePlan::new(self.zip_max_entries);
        // Each folder of an uploaded tree becomes one directory of the archive,
        // so a package arrives with its links where it expects them.
        let mut directories: HashMap<String, NodeId> = HashMap::new();
        for entry in entries {
            let mut parent = None;
            let mut path = String::new();
            for segment in entry
                .directory
                .split('/')
                .filter(|segment| !segment.is_empty())
            {
                if !path.is_empty() {
                    path.push('/');
                }
                path.push_str(segment);
                parent = Some(match directories.get(&path) {
                    Some(node) => *node,
                    None => {
                        let node = plan.directory(parent, segment).map_err(plan_error)?;
                        directories.insert(path.clone(), node);
                        node
                    }
                });
            }
            plan.file(
                parent,
                &entry.name,
                ArchiveSource {
                    object_key: entry.object_key,
                    provider: entry.provider,
                    size: u64::try_from(entry.size_bytes).unwrap_or(0),
                },
            )
            .map_err(plan_error)?;
        }
        let prepared = self
            .downloads
            .prepare_archive(plan)
            .await
            .map_err(|error| ReverseShareError::Api(error.api_error()))?;
        let base = record
            .name
            .as_deref()
            .map(sanitize_segment)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| record.alias.clone());
        Ok(ReceivedArchive {
            filename: format!("{base}.zip"),
            prepared,
        })
    }

    pub async fn content(
        &self,
        owner: UserId,
        id: ReceivedFileId,
        headers: &HeaderMap,
    ) -> Result<Delivery, DownloadError> {
        self.ensure_retained(owner, id).await?;
        self.downloads
            .deliver(DownloadRequest {
                owner,
                file: id.into(),
                headers,
            })
            .await
    }

    /// A received file past its retention is gone for its owner even before
    /// the reaper removes it.
    async fn ensure_retained(
        &self,
        owner: UserId,
        id: ReceivedFileId,
    ) -> Result<(), DownloadError> {
        let now = self.now().map_err(|_| DownloadError::NotFound)?;
        match repo::find_received(self.pools.reader().executor(), owner, id, now).await {
            Ok(Some(_)) => Ok(()),
            Ok(None) => Err(DownloadError::NotFound),
            Err(error) => {
                tracing::error!(
                    kind = error.kind(),
                    "a received file could not be looked up"
                );
                Err(DownloadError::NotFound)
            }
        }
    }

    pub async fn delete_received(
        &self,
        caller: &ReverseShareCaller,
        id: ReceivedFileId,
    ) -> Result<(), ReverseShareError> {
        let now = self.now()?;
        self.pools
            .write_tx(self.clock.as_ref(), "received_files.delete", async |tx| {
                let found = repo::find_received(tx.executor(), caller.owner, id, now)
                    .await?
                    .ok_or(ReverseShareError::ReceivedNotFound)?;
                if !repo::delete_received(tx.executor(), caller.owner, &id.to_string()).await? {
                    return Err(ReverseShareError::ReceivedNotFound);
                }
                let size = size_of(found.record.size_bytes)?;
                tombstone(
                    tx,
                    self.clock.as_ref(),
                    &[found.storage_object_id],
                    DeletionReason::ReceivedDeleted,
                )
                .await?;
                decrement_used(tx, caller.owner, size).await?;
                repo::remove_received_counters(
                    tx.executor(),
                    &found.reverse_share_id,
                    1,
                    size.to_i64(),
                )
                .await?;
                let event = self
                    .event(
                        caller,
                        actions::received_file_deleted(size.get()),
                        TargetType::ReceivedFile,
                        &id.to_string(),
                        now,
                    )
                    .with_target(
                        Target::new(TargetType::ReceivedFile)
                            .id(&id.to_string())
                            .label(&found.record.name),
                    );
                self.audit.record_in_tx(tx, &event).await?;
                Ok::<_, ReverseShareError>(())
            })
            .await
    }

    /// Moves a received file into My Files: the same stored bytes become a My
    /// Files file below `folder`, in the folder tree it was uploaded in. No
    /// byte is copied and the owner's usage does not change (a received file
    /// already counts against the quota); the link keeps counting it, so its
    /// limit still holds what its uploaders were promised.
    pub async fn move_received(
        &self,
        caller: &ReverseShareCaller,
        id: ReceivedFileId,
        folder: Option<FolderId>,
    ) -> Result<MovedFileView, ReverseShareError> {
        let now = self.now()?;
        self.pools
            .write_tx(self.clock.as_ref(), "received_files.move", async |tx| {
                let source = repo::find_received(tx.executor(), caller.owner, id, now)
                    .await?
                    .ok_or(ReverseShareError::ReceivedNotFound)?;
                let mut tree = MoveTree::new(folder);
                self.move_in_tx(tx, caller, &source, &mut tree, now).await
            })
            .await
    }

    /// Moves every received file of a link into My Files in one transaction:
    /// all of them land, each in its uploaded folder tree below `folder`, or
    /// none does.
    pub async fn move_all_received(
        &self,
        caller: &ReverseShareCaller,
        id: ReverseShareId,
        folder: Option<FolderId>,
    ) -> Result<MovedFilesView, ReverseShareError> {
        let now = self.now()?;
        self.pools
            .write_tx(self.clock.as_ref(), "received_files.move_all", async |tx| {
                repo::find_owned(tx.executor(), caller.owner, id)
                    .await?
                    .ok_or(ReverseShareError::NotFound)?;
                let sources = repo::list_movable(tx.executor(), caller.owner, id, now).await?;
                let mut tree = MoveTree::new(folder);
                let mut moved = MovedFilesView {
                    moved: 0,
                    renamed: 0,
                };
                for source in &sources {
                    let view = self.move_in_tx(tx, caller, source, &mut tree, now).await?;
                    moved.moved += 1;
                    moved.renamed += u64::from(view.renamed_to.is_some());
                }
                Ok(moved)
            })
            .await
    }

    async fn move_in_tx(
        &self,
        tx: &mut WriteTx<'_>,
        caller: &ReverseShareCaller,
        source: &repo::ReceivedObject,
        tree: &mut MoveTree,
        now: Timestamp,
    ) -> Result<MovedFileView, ReverseShareError> {
        let size = size_of(source.record.size_bytes)?;
        let directory = DirectoryPath::parse_prefix(&source.record.directory).map_err(|_| {
            ReverseShareError::RepositoryInvariant {
                column: "directory",
            }
        })?;
        let folder = tree
            .resolve(tx, self.clock.as_ref(), caller.owner, &directory, now)
            .await?;
        let mime_source: String =
            sqlx::query_scalar("SELECT mime_source FROM received_files WHERE id = ?1")
                .bind(source.record.id.to_string())
                .fetch_one(tx.executor())
                .await?;
        let file_id = FileId::generate(self.clock.as_ref());
        let namespace = if folder.is_some() {
            NameNamespace::FilesInFolder
        } else {
            NameNamespace::FilesAtRoot
        };
        let sql = format!(
            "INSERT INTO files (id, owner_id, folder_id, storage_object_id, name, name_normalized,
                extension, size_bytes, mime_type, mime_source, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11) {}",
            namespace.conflict_clause()
        );
        let mut names = NameAttempts::parse(&source.record.name)
            .map_err(|_| ReverseShareError::RepositoryInvariant { column: "name" })?;
        let name = loop {
            let candidate = names.next_candidate().map_err(|_| {
                ReverseShareError::Api(ApiError::new(
                    crate::domain::error_code::ErrorCode::FileNameConflict,
                ))
            })?;
            let result = sqlx::query(crate::infra::db::composed_sql(&sql))
                .bind(file_id.to_string())
                .bind(caller.owner.to_string())
                .bind(folder.map(|folder| folder.to_string()))
                .bind(source.storage_object_id.to_string())
                .bind(candidate.display())
                .bind(candidate.normalized())
                .bind(candidate.extension())
                .bind(size.to_i64())
                .bind(&source.record.mime_type)
                .bind(&mime_source)
                .bind(now.to_string())
                .execute(tx.executor())
                .await?;
            if let Attempt::Stored(()) = Attempt::from_insert(&result) {
                break candidate.display().to_owned();
            }
        };
        // The stored object now belongs to the My Files file: the received
        // row goes without a tombstone, a usage change or a counter change.
        if !repo::delete_received(tx.executor(), caller.owner, &source.record.id.to_string())
            .await?
        {
            return Err(ReverseShareError::ReceivedNotFound);
        }
        let view = MovedFileView {
            file_id: file_id.to_string(),
            name: name.clone(),
            folder_id: folder.map(|folder| folder.to_string()),
            size_bytes: size.to_i64(),
            renamed_to: (name != source.record.name).then(|| name.clone()),
        };
        let event = self
            .event(
                caller,
                actions::received_file_moved(&view.file_id, size.get()),
                TargetType::ReceivedFile,
                &source.record.id.to_string(),
                now,
            )
            .with_target(
                Target::new(TargetType::ReceivedFile)
                    .id(&source.record.id.to_string())
                    .label(&source.record.name),
            );
        self.audit.record_in_tx(tx, &event).await?;
        Ok(view)
    }

    async fn view_in_tx(
        &self,
        connection: &mut SqliteConnection,
        owner: UserId,
        id: ReverseShareId,
        now: Timestamp,
    ) -> Result<ReverseShareView, ReverseShareError> {
        let record = repo::find_owned(connection, owner, id)
            .await?
            .ok_or(ReverseShareError::NotFound)?;
        Ok(ReverseShareView::new(record, now))
    }

    fn check_expiry(
        &self,
        expires_at: Option<Option<Timestamp>>,
        now: Timestamp,
    ) -> Result<(), ReverseShareError> {
        let Some(expires_at) = expires_at else {
            return Ok(());
        };
        let cap = self
            .settings
            .load()
            .public_links
            .max_public_link_lifetime_days;
        match (expires_at, cap) {
            (Some(at), _) if at <= now => Err(ReverseShareError::invalid(&["expiresAt"])),
            (None, Some(_)) => Err(ReverseShareError::LifetimeExceeded),
            (Some(at), Some(days)) if at > days_after(now, days) => {
                Err(ReverseShareError::LifetimeExceeded)
            }
            _ => Ok(()),
        }
    }

    fn event(
        &self,
        caller: &ReverseShareCaller,
        spec: actions::ActionSpec,
        target: TargetType,
        id: &str,
        now: Timestamp,
    ) -> AuditEvent {
        AuditEvent::new(spec, caller.actor(), Outcome::Success, now)
            .with_target(Target::new(target).id(id))
            .with_client(caller.client.clone())
    }
}

pub fn days_after(now: Timestamp, days: u32) -> Timestamp {
    now.get()
        .checked_add(Duration::days(i64::from(days)))
        .and_then(|at| Timestamp::try_from(at).ok())
        .unwrap_or(Timestamp::MAX)
}

fn size_of(bytes: i64) -> Result<ByteSize, ReverseShareError> {
    ByteSize::try_from(bytes).map_err(|_| ReverseShareError::RepositoryInvariant {
        column: "size_bytes",
    })
}

/// Invitations go out only for a link that takes uploads right now.
fn ensure_mailable(record: &ReverseShareRecord, now: Timestamp) -> Result<(), ReverseShareError> {
    ensure_open(record, true, now)?;
    if record.max_files.is_some_and(|max| record.file_count >= max) {
        return Err(ReverseShareError::LimitReached {
            limit: LinkLimit::Files,
        });
    }
    if record
        .max_total_bytes
        .is_some_and(|max| record.total_bytes >= max)
    {
        return Err(ReverseShareError::LimitReached {
            limit: LinkLimit::TotalBytes,
        });
    }
    Ok(())
}

fn cursor_key(record: &ReverseShareRecord, field: &'static SortField) -> CursorKey {
    let value = match field.name() {
        "updatedAt" => record.updated_at.to_string(),
        _ => record.created_at.to_string(),
    };
    CursorKey::new(SortValue::Text(value), record.id)
}

const fn plan_error(error: PlanError) -> ReverseShareError {
    match error {
        PlanError::TooManyEntries { .. } => ReverseShareError::Api(ApiError::new(
            crate::domain::error_code::ErrorCode::ArchiveTooLarge,
        )),
        PlanError::Unnameable => ReverseShareError::RepositoryInvariant {
            column: "archive_name",
        },
    }
}

async fn choose_alias(
    connection: &mut SqliteConnection,
    requested: Option<&Alias>,
) -> Result<Alias, ReverseShareError> {
    if let Some(alias) = requested {
        if repo::alias_taken(&mut *connection, alias.as_str()).await? {
            return Err(ReverseShareError::AliasTaken);
        }
        return Ok(alias.clone());
    }
    for _ in 0..ALIAS_ATTEMPTS {
        let alias = Alias::generate().map_err(|_| ReverseShareError::Crypto)?;
        if !alias.is_reserved() && !repo::alias_taken(&mut *connection, alias.as_str()).await? {
            return Ok(alias);
        }
    }
    Err(ReverseShareError::AliasTaken)
}

fn public_id() -> Result<String, ReverseShareError> {
    let mut id = String::with_capacity(PUBLIC_ID_LEN);
    let mut entropy = [0_u8; 32];
    while id.len() < PUBLIC_ID_LEN {
        getrandom::fill(&mut entropy).map_err(|_| ReverseShareError::Crypto)?;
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

async fn hash(password: String) -> Result<Secret<String>, ReverseShareError> {
    tokio::task::spawn_blocking(move || hash_password(password.as_bytes()))
        .await
        .map_err(|_| ReverseShareError::Crypto)?
        .map_err(ReverseShareError::from)
}

/// The administrator turned link mails off.
fn link_mail_disabled() -> ReverseShareError {
    ReverseShareError::Api(ApiError::new(
        crate::domain::error_code::ErrorCode::LinkMailDisabled,
    ))
}

fn folder_error(error: FolderError) -> ReverseShareError {
    match error {
        FolderError::NotFound | FolderError::Deleting => ReverseShareError::FolderNotFound,
        FolderError::DepthExceeded => ReverseShareError::Api(ApiError::new(
            crate::domain::error_code::ErrorCode::FolderDepthExceeded,
        )),
        FolderError::Db(error) => ReverseShareError::Db(error),
        _ => ReverseShareError::RepositoryInvariant { column: "folders" },
    }
}

/// The My Files folders a move lands in: the destination, then below it the
/// folder tree each file was uploaded in, created where missing and joined
/// where a folder of that name is already there. Resolved once per folder for
/// a whole link.
struct MoveTree {
    destination: Option<FolderId>,
    /// The destination's checked depth below the root; `None` until first used.
    depth: Option<i64>,
    resolved: HashMap<String, (FolderId, i64)>,
}

impl MoveTree {
    fn new(destination: Option<FolderId>) -> Self {
        Self {
            destination,
            depth: None,
            resolved: HashMap::new(),
        }
    }

    async fn resolve(
        &mut self,
        tx: &mut WriteTx<'_>,
        clock: &dyn Clock,
        owner: UserId,
        directory: &DirectoryPath,
        now: Timestamp,
    ) -> Result<Option<FolderId>, ReverseShareError> {
        let depth = match self.depth {
            Some(depth) => depth,
            None => {
                let depth = match self.destination {
                    Some(folder) => {
                        let target = resolve_writable_folder(&mut *tx.executor(), owner, folder)
                            .await
                            .map_err(folder_error)?;
                        i64::from(target.depth) + 1
                    }
                    None => 0,
                };
                self.depth = Some(depth);
                depth
            }
        };
        let mut folder = self.destination;
        let mut depth = depth;
        let mut key = String::new();
        for segment in directory.segments() {
            key.push('/');
            key.push_str(segment.normalized());
            if let Some(&(id, below)) = self.resolved.get(&key) {
                folder = Some(id);
                depth = below;
                continue;
            }
            let step = ensure_child_in_tx(tx, clock, owner, folder, depth, segment, now)
                .await
                .map_err(folder_error)?;
            folder = Some(step.id);
            depth += 1;
            self.resolved.insert(key.clone(), (step.id, depth));
        }
        Ok(folder)
    }
}

#[cfg(test)]
mod tests {
    use super::{public_id, PUBLIC_ID_LEN};

    #[test]
    fn unit_reverse_share_public_id_shape() {
        let id = public_id().unwrap();
        assert_eq!(id.len(), PUBLIC_ID_LEN);
        assert!(id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()));
    }
}
