use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use http::HeaderMap;
use time::Duration;

use crate::domain::clock::Clock;
use crate::domain::id::Id;
use crate::domain::secret::Secret;
use crate::domain::time::Timestamp;
use crate::features::audit::model::ClientMetadata;
use crate::features::downloads::archive::{ArchivePlan, ArchiveSource, PlanError, PreparedArchive};
use crate::features::downloads::zip::{sanitize_segment, NodeId};
use crate::features::downloads::{Delivery, DownloadError, DownloadRequest, DownloadService};
use crate::features::email::model::{DisplayText, FileNames, MailKind, MailParams, NewMail};
use crate::features::email::owner::{owner_contact, NOTIFY_FILE_NAMES, NOTIFY_INTERVAL};
use crate::features::email::EmailService;
use crate::features::files::FileId;
use crate::features::folders::{folder_byte_totals, FolderId, MAX_FOLDER_DEPTH};
use crate::infra::crypto::password::{verify_password, DummyPasswordHash, PasswordVerification};
use crate::infra::crypto::token::Token;
use crate::infra::crypto::CryptoError;
use crate::infra::db::{DbPools, WriteTx};
use crate::infra::http::cookies::{self, CookiePolicy};

use super::error::PublicShareError;
use super::model::{
    normalize_alias, ArchiveSelection, ChainLink, PublicShare, PublicShareEntry,
    PublicShareEntryKind, PublicShareFolder, PublicShareListing, ShareRow, MAX_LISTED_CHILDREN,
};
use super::repo::{self, EventKind, FileSource, NewEvent, NewGrant, SubFolder};

/// Longest life of a visitor grant; an earlier share expiry shortens it.
pub const GRANT_LIFETIME: Duration = Duration::hours(12);
/// Live grants one client address may hold for one share; older ones are
/// revoked when a new one is issued.
pub const MAX_GRANTS_PER_CLIENT: i64 = 20;
/// Failed password attempts per share, across all clients, per window.
/// Wrong passwords a share accepts from all clients together per window.
pub const PASSWORD_FAILURE_BUDGET: i64 = 20;
pub const PASSWORD_FAILURE_WINDOW: Duration = Duration::hours(1);
/// Wrong passwords one client address may send to one share per window.
pub const CLIENT_FAILURE_BUDGET: i64 = 5;
pub const CLIENT_FAILURE_WINDOW: Duration = Duration::minutes(15);
/// Once a share has had [`PASSWORD_FAILURE_BUDGET`] wrong passwords in the
/// window it is slowed down, not locked: it takes one attempt per interval
/// from any client, while each address keeps its own hard budget.
pub const SHARE_SLOWDOWN: Duration = Duration::seconds(3);
/// One grant counts at most one view per window.
pub const VIEW_WINDOW: Duration = Duration::minutes(30);

pub enum GrantMarker {}
pub enum EventMarker {}

/// A newly issued grant; the token is shown only in the cookie.
pub struct IssuedGrant {
    pub cookie_name: String,
    pub token: Secret<String>,
    pub max_age_seconds: u64,
}

/// An authorized, counted archive ready to stream.
pub struct PublicArchive {
    pub filename: String,
    pub prepared: PreparedArchive,
}

/// One top-level item of an archive.
enum Top {
    File(FileSource),
    Folder { id: String, name: String },
}

#[derive(Clone)]
pub struct PublicShareService {
    pools: DbPools,
    clock: Arc<dyn Clock>,
    downloads: DownloadService,
    cookies: CookiePolicy,
    dummy: Arc<DummyPasswordHash>,
    zip_max_entries: u32,
    email: EmailService,
}

impl PublicShareService {
    pub fn new(
        pools: DbPools,
        clock: Arc<dyn Clock>,
        downloads: DownloadService,
        cookies: CookiePolicy,
        zip_max_entries: u32,
        email: EmailService,
    ) -> Result<Self, CryptoError> {
        Ok(Self {
            pools,
            clock,
            downloads,
            cookies,
            dummy: Arc::new(DummyPasswordHash::new()?),
            zip_max_entries,
            email,
        })
    }

    pub const fn cookie_policy(&self) -> CookiePolicy {
        self.cookies
    }

    fn now(&self) -> Result<Timestamp, PublicShareError> {
        Ok(Timestamp::try_from(self.clock.now())?)
    }

    fn before(now: Timestamp, span: Duration) -> Result<Timestamp, PublicShareError> {
        let at = now
            .get()
            .checked_sub(span)
            .ok_or(PublicShareError::RepositoryInvariant { column: "at" })?;
        Ok(Timestamp::try_from(at)?)
    }

    async fn find(&self, alias: &str) -> Result<Option<ShareRow>, PublicShareError> {
        match normalize_alias(alias) {
            Some(alias) => repo::find_by_alias(self.pools.reader().executor(), &alias).await,
            None => Ok(None),
        }
    }

    /// The share, when it is open (limits are checked where they apply).
    async fn open_share(&self, alias: &str, now: Timestamp) -> Result<ShareRow, PublicShareError> {
        self.find(alias)
            .await?
            .filter(|share| share.open(now))
            .ok_or(PublicShareError::NotAvailable)
    }

    /// The id of the live grant the request presents for this share.
    async fn presented_grant(
        &self,
        share: &ShareRow,
        headers: &HeaderMap,
        now: Timestamp,
    ) -> Result<Option<String>, PublicShareError> {
        let Ok(Some(value)) = cookies::read(headers, &share.cookie_name()) else {
            return Ok(None);
        };
        let Ok(token) = Token::decode(&value) else {
            return Ok(None);
        };
        repo::live_grant(
            self.pools.reader().executor(),
            &share.id,
            token.digest().as_str(),
            now,
        )
        .await
    }

    async fn require_grant(
        &self,
        share: &ShareRow,
        headers: &HeaderMap,
        now: Timestamp,
    ) -> Result<String, PublicShareError> {
        match self.presented_grant(share, headers, now).await? {
            Some(grant) => Ok(grant),
            // Past its limits a share only exists for the grants it already has.
            None if share.exhausted() => Err(PublicShareError::NotAvailable),
            None => Err(PublicShareError::GrantRequired),
        }
    }

    pub async fn meta(
        &self,
        alias: &str,
        headers: &HeaderMap,
    ) -> Result<PublicShare, PublicShareError> {
        let now = self.now()?;
        let share = self.open_share(alias, now).await?;
        let granted = self.presented_grant(&share, headers, now).await?.is_some();
        if share.exhausted() && !granted {
            return Err(PublicShareError::NotAvailable);
        }
        Ok(PublicShare {
            alias: share.alias.clone(),
            name: share.name.clone(),
            description: share.description.clone(),
            owner_name: share.show_owner.then(|| share.owner_name.clone()),
            password_required: share.password_hash.is_some(),
            granted,
            expires_at: share.expires_at.map(|at| at.to_string()),
            created_at: share.created_at.to_string(),
            item_count: share.item_count,
        })
    }

    pub async fn authorize(
        &self,
        alias: &str,
        password: Option<String>,
        client: &ClientMetadata,
    ) -> Result<IssuedGrant, PublicShareError> {
        let now = self.now()?;
        let share = self
            .find(alias)
            .await?
            .filter(|share| share.open(now) && !share.exhausted());
        // The attempt is recorded as a failure before the password is
        // checked, in the transaction that reads the budget, so parallel
        // guesses cannot all pass the check. A right password withdraws it.
        let reserved = match share.as_ref().filter(|share| share.password_hash.is_some()) {
            Some(share) => Some(self.reserve_attempt(share, client, now).await?),
            None => None,
        };
        let stored = share.as_ref().and_then(|share| share.password_hash.clone());
        let verified = self.verify(password, stored).await?;
        let share = share.ok_or(PublicShareError::NotAvailable)?;
        let protected = share.password_hash.is_some();
        if protected && !verified {
            return Err(PublicShareError::PasswordInvalid);
        }
        if let Some(attempt) = reserved {
            self.pools
                .write_tx(
                    self.clock.as_ref(),
                    "public_shares.attempt_ok",
                    async |tx| repo::delete_event(tx.executor(), &share.id, &attempt).await,
                )
                .await?;
        }
        self.issue(&share, protected, client, now).await
    }

    /// Records one password attempt as a failure before it is checked. An
    /// address over its own budget is refused outright; a share over its
    /// shared budget only takes one attempt per [`SHARE_SLOWDOWN`].
    async fn reserve_attempt(
        &self,
        share: &ShareRow,
        client: &ClientMetadata,
        now: Timestamp,
    ) -> Result<String, PublicShareError> {
        let client_since = Self::before(now, CLIENT_FAILURE_WINDOW)?;
        let share_since = Self::before(now, PASSWORD_FAILURE_WINDOW)?;
        let event_id = Id::<EventMarker>::generate(self.clock.as_ref()).to_string();
        self.pools
            .write_tx(
                self.clock.as_ref(),
                "public_shares.password_attempt",
                async |tx| {
                    let limited = client.limit_ip();
                    if let Some(ip) = limited.as_deref() {
                        let (failures, oldest) = repo::password_failures_from(
                            tx.executor(),
                            &share.id,
                            ip,
                            client_since,
                        )
                        .await?;
                        if failures >= CLIENT_FAILURE_BUDGET {
                            return Err(PublicShareError::FailureBudget {
                                retry_after: retry_after(oldest, CLIENT_FAILURE_WINDOW, now),
                            });
                        }
                    }
                    let (failures, _) =
                        repo::password_failures(tx.executor(), &share.id, share_since).await?;
                    if failures >= PASSWORD_FAILURE_BUDGET {
                        let newest =
                            repo::newest_password_failure(tx.executor(), &share.id).await?;
                        if let Some(newest) =
                            newest.filter(|at| now.get() - at.get() < SHARE_SLOWDOWN)
                        {
                            return Err(PublicShareError::FailureBudget {
                                retry_after: retry_after(Some(newest), SHARE_SLOWDOWN, now),
                            });
                        }
                    }
                    let mut failed = event(&event_id, share, EventKind::PasswordFail, now, client);
                    failed.ip = limited.as_deref();
                    repo::insert_event(tx.executor(), &failed).await?;
                    Ok(event_id.clone())
                },
            )
            .await
    }

    /// Always one Argon2id verification, against the share's hash or a dummy,
    /// so the time taken says nothing about the share.
    async fn verify(
        &self,
        password: Option<String>,
        stored: Option<String>,
    ) -> Result<bool, PublicShareError> {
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
                        "a stored share password hash is not a valid Argon2id PHC string"
                    );
                    dummy.verify(bytes);
                    false
                }
            }
        })
        .await
        .map_err(|_| PublicShareError::Crypto)
    }

    async fn issue(
        &self,
        share: &ShareRow,
        protected: bool,
        client: &ClientMetadata,
        now: Timestamp,
    ) -> Result<IssuedGrant, PublicShareError> {
        let lifetime_end = now
            .get()
            .checked_add(GRANT_LIFETIME)
            .and_then(|at| Timestamp::try_from(at).ok())
            .unwrap_or(Timestamp::MAX);
        let expires_at = share
            .expires_at
            .map_or(lifetime_end, |at| at.min(lifetime_end));
        let max_age = (expires_at.get() - now.get()).whole_seconds().max(1);
        let token = Token::mint().map_err(|_| PublicShareError::Crypto)?;
        let digest = token.digest();
        let grant_id = Id::<GrantMarker>::generate(self.clock.as_ref()).to_string();
        self.pools
            .write_tx(self.clock.as_ref(), "public_shares.authorize", async |tx| {
                let inserted = repo::insert_grant(
                    tx.executor(),
                    &NewGrant {
                        id: &grant_id,
                        share: &share.id,
                        token_hash: digest.as_str(),
                        at: now,
                        expires_at,
                        ip: client.client_ip(),
                        user_agent: client.user_agent(),
                        password_hash: share.password_hash.as_deref(),
                    },
                )
                .await?;
                if !inserted {
                    return Err(PublicShareError::NotAvailable);
                }
                repo::cap_grants(
                    tx.executor(),
                    &share.id,
                    client.client_ip(),
                    now,
                    MAX_GRANTS_PER_CLIENT,
                )
                .await?;
                if protected {
                    let event_id = Id::<EventMarker>::generate(self.clock.as_ref()).to_string();
                    repo::insert_event(
                        tx.executor(),
                        &event(&event_id, share, EventKind::PasswordOk, now, client)
                            .with_grant(&grant_id),
                    )
                    .await?;
                }
                Ok::<_, PublicShareError>(())
            })
            .await?;
        Ok(IssuedGrant {
            cookie_name: share.cookie_name(),
            token: token.encode(),
            max_age_seconds: u64::try_from(max_age).unwrap_or(1),
        })
    }

    pub async fn listing(
        &self,
        alias: &str,
        folder: Option<&str>,
        headers: &HeaderMap,
        client: &ClientMetadata,
    ) -> Result<PublicShareListing, PublicShareError> {
        let now = self.now()?;
        let share = self.open_share(alias, now).await?;
        let grant = self.require_grant(&share, headers, now).await?;
        let mut listing = match folder {
            None => PublicShareListing {
                folder: None,
                path: Vec::new(),
                items: repo::root_items(self.pools.reader().executor(), &share).await?,
            },
            Some(folder) => self.folder_listing(&share, folder).await?,
        };
        self.fill_folder_sizes(&share, &mut listing.items).await?;
        self.count_view(&share, &grant, client, now).await?;
        Ok(listing)
    }

    async fn folder_listing(
        &self,
        share: &ShareRow,
        folder: &str,
    ) -> Result<PublicShareListing, PublicShareError> {
        let folder = folder
            .parse::<FolderId>()
            .map_err(|_| PublicShareError::FolderNotFound)?
            .to_string();
        let reader = self.pools.reader().executor();
        let chain = repo::chain(reader, share, &folder).await?;
        let path = shared_path(&chain).ok_or(PublicShareError::FolderNotFound)?;
        let mut items = repo::child_folders(reader, share, &folder, MAX_LISTED_CHILDREN).await?;
        items.extend(repo::child_files(reader, share, &folder, MAX_LISTED_CHILDREN).await?);
        Ok(PublicShareListing {
            folder: path.last().cloned(),
            path,
            items,
        })
    }

    /// Folder sizes as My Files reports them: every file below, at any depth.
    async fn fill_folder_sizes(
        &self,
        share: &ShareRow,
        items: &mut [PublicShareEntry],
    ) -> Result<(), PublicShareError> {
        let folders: Vec<FolderId> = items
            .iter()
            .filter(|item| item.kind == PublicShareEntryKind::Folder)
            .filter_map(|item| item.id.parse().ok())
            .collect();
        if folders.is_empty() {
            return Ok(());
        }
        let totals =
            folder_byte_totals(self.pools.reader().executor(), share.owner, folders).await?;
        for item in items
            .iter_mut()
            .filter(|item| item.kind == PublicShareEntryKind::Folder)
        {
            let total = item
                .id
                .parse::<FolderId>()
                .ok()
                .and_then(|id| totals.get(&id).copied());
            item.size_bytes = Some(total.unwrap_or(0));
        }
        Ok(())
    }

    async fn count_view(
        &self,
        share: &ShareRow,
        grant: &str,
        client: &ClientMetadata,
        now: Timestamp,
    ) -> Result<(), PublicShareError> {
        let since = Self::before(now, VIEW_WINDOW)?;
        if repo::view_counted_since(self.pools.reader().executor(), &share.id, grant, since).await?
        {
            return Ok(());
        }
        let event_id = Id::<EventMarker>::generate(self.clock.as_ref()).to_string();
        self.pools
            .write_tx(self.clock.as_ref(), "public_shares.view", async |tx| {
                if repo::view_counted_since(tx.executor(), &share.id, grant, since).await? {
                    return Ok(());
                }
                // At the limit the existing grant is still served, uncounted.
                if repo::count_view(tx.executor(), &share.id, now).await? {
                    repo::insert_event(
                        tx.executor(),
                        &event(&event_id, share, EventKind::View, now, client).with_grant(grant),
                    )
                    .await?;
                }
                Ok::<_, PublicShareError>(())
            })
            .await
    }

    /// Authorizes one file of the share and hands it to the download service
    /// as its owner. The outer error is the share's answer; the inner one is
    /// the download's own.
    pub async fn content(
        &self,
        alias: &str,
        file: &str,
        headers: &HeaderMap,
        client: &ClientMetadata,
    ) -> Result<Result<Delivery, DownloadError>, PublicShareError> {
        let now = self.now()?;
        let share = self.open_share(alias, now).await?;
        let grant = self.require_grant(&share, headers, now).await?;
        let file = file
            .parse::<FileId>()
            .map_err(|_| PublicShareError::FileNotFound)?;
        self.reachable_file(&share, &file.to_string()).await?;
        self.count_download(
            &share,
            &grant,
            &file.to_string(),
            EventKind::DownloadSingle,
            client,
            now,
        )
        .await?;
        let delivery = self
            .downloads
            .deliver(DownloadRequest {
                owner: share.owner,
                file: file.into(),
                headers,
            })
            .await;
        Ok(delivery)
    }

    /// Checks that the share reaches the file: a root item, or a file below a
    /// shared folder, with no ancestor being deleted.
    async fn reachable_file(&self, share: &ShareRow, file: &str) -> Result<(), PublicShareError> {
        let reader = self.pools.reader().executor();
        let placement = repo::file_placement(reader, share, file)
            .await?
            .ok_or(PublicShareError::FileNotFound)?;
        let chain = match &placement.folder {
            Some(folder) => repo::chain(reader, share, folder).await?,
            None => Vec::new(),
        };
        let hidden = chain.iter().any(|link| link.deleting);
        let below_shared = chain.iter().any(|link| link.shared);
        if hidden || !(placement.direct || below_shared) {
            return Err(PublicShareError::FileNotFound);
        }
        Ok(())
    }

    /// Authorizes the selection (or the whole share), counts the files this
    /// grant has not downloaded yet and prepares the archive. The outer error
    /// is the share's answer; the inner one is the download's own.
    pub async fn archive(
        &self,
        alias: &str,
        selection: ArchiveSelection,
        headers: &HeaderMap,
        client: &ClientMetadata,
    ) -> Result<Result<PublicArchive, DownloadError>, PublicShareError> {
        let now = self.now()?;
        let share = self.open_share(alias, now).await?;
        let grant = self.require_grant(&share, headers, now).await?;
        let whole = selection.is_empty();
        let tops = if whole {
            self.root_tops(&share).await?
        } else {
            self.selected_tops(&share, &selection).await?
        };
        let single_folder = match tops.as_slice() {
            [Top::Folder { name, .. }] if !whole => Some(name.clone()),
            _ => None,
        };
        let (plan, files) = self.plan(&share, tops).await?;
        let prepared = match self.downloads.prepare_archive(plan).await {
            Ok(prepared) => prepared,
            Err(error) => return Ok(Err(error)),
        };
        let kind = if whole {
            EventKind::DownloadAll
        } else {
            EventKind::DownloadSelected
        };
        self.count_archive(&share, &grant, &files, kind, client, now)
            .await?;
        let base = single_folder
            .or_else(|| share.name.clone())
            .unwrap_or_else(|| share.alias.clone());
        Ok(Ok(PublicArchive {
            filename: format!("{}.zip", sanitize_segment(&base)),
            prepared,
        }))
    }

    async fn root_tops(&self, share: &ShareRow) -> Result<Vec<Top>, PublicShareError> {
        let reader = self.pools.reader().executor();
        let mut tops = Vec::new();
        for item in repo::root_items(reader, share).await? {
            match item.kind {
                PublicShareEntryKind::Folder => tops.push(Top::Folder {
                    id: item.id,
                    name: item.name,
                }),
                PublicShareEntryKind::File => {
                    // Gone since the listing query: left out like any hidden item.
                    if let Some(source) = repo::file_source(reader, share, &item.id).await? {
                        tops.push(Top::File(source));
                    }
                }
            }
        }
        Ok(tops)
    }

    /// Every named id must be reachable exactly as for content and listing.
    async fn selected_tops(
        &self,
        share: &ShareRow,
        selection: &ArchiveSelection,
    ) -> Result<Vec<Top>, PublicShareError> {
        let reader = self.pools.reader().executor();
        let mut tops = Vec::new();
        let mut seen = HashSet::new();
        for file in &selection.files {
            let file = file
                .parse::<FileId>()
                .map_err(|_| PublicShareError::FileNotFound)?
                .to_string();
            if !seen.insert(file.clone()) {
                continue;
            }
            self.reachable_file(share, &file).await?;
            let source = repo::file_source(reader, share, &file)
                .await?
                .ok_or(PublicShareError::FileNotFound)?;
            tops.push(Top::File(source));
        }
        for folder in &selection.folders {
            let folder = folder
                .parse::<FolderId>()
                .map_err(|_| PublicShareError::FolderNotFound)?
                .to_string();
            if !seen.insert(folder.clone()) {
                continue;
            }
            let chain = repo::chain(reader, share, &folder).await?;
            shared_path(&chain).ok_or(PublicShareError::FolderNotFound)?;
            tops.push(Top::Folder {
                name: chain[0].name.clone(),
                id: folder,
            });
        }
        Ok(tops)
    }

    /// Lays the items out: a top-level folder becomes a directory holding its
    /// whole tree. An item that already lies inside another selected folder
    /// is written once, inside that folder.
    async fn plan(
        &self,
        share: &ShareRow,
        tops: Vec<Top>,
    ) -> Result<(ArchivePlan, Vec<String>), PublicShareError> {
        let reader = self.pools.reader().executor();
        let limit = i64::from(self.zip_max_entries).saturating_add(1);
        let depth = MAX_FOLDER_DEPTH;
        let mut trees: HashMap<String, (Vec<SubFolder>, Vec<FileSource>)> = HashMap::new();
        for top in &tops {
            if let Top::Folder { id, .. } = top {
                let folders = repo::subtree_folders(reader, share, id, depth, limit).await?;
                let files = repo::subtree_files(reader, share, id, depth, limit).await?;
                trees.insert(id.clone(), (folders, files));
            }
        }
        let below: HashSet<&str> = trees
            .values()
            .flat_map(|(folders, _)| folders.iter().map(|folder| folder.id.as_str()))
            .collect();
        let covered: HashSet<&str> = below
            .iter()
            .copied()
            .chain(trees.keys().map(String::as_str))
            .collect();

        let mut plan = ArchivePlan::new(self.zip_max_entries);
        let mut files = Vec::new();
        for top in &tops {
            match top {
                Top::File(source) => {
                    if source
                        .folder
                        .as_deref()
                        .is_some_and(|folder| covered.contains(folder))
                    {
                        continue;
                    }
                    self.add_file(&mut plan, None, source)?;
                    files.push(source.id.clone());
                }
                Top::Folder { id, name } => {
                    if below.contains(id.as_str()) {
                        continue;
                    }
                    let Some((subfolders, subfiles)) = trees.get(id) else {
                        continue;
                    };
                    let root = plan.directory(None, name).map_err(plan_error)?;
                    let mut nodes: HashMap<&str, NodeId> = HashMap::from([(id.as_str(), root)]);
                    for folder in subfolders {
                        let Some(&parent) = nodes.get(folder.parent.as_str()) else {
                            continue;
                        };
                        let node = plan
                            .directory(Some(parent), &folder.name)
                            .map_err(plan_error)?;
                        nodes.insert(folder.id.as_str(), node);
                    }
                    for source in subfiles {
                        let Some(&parent) = source
                            .folder
                            .as_deref()
                            .and_then(|folder| nodes.get(folder))
                        else {
                            continue;
                        };
                        self.add_file(&mut plan, Some(parent), source)?;
                        files.push(source.id.clone());
                    }
                }
            }
        }
        Ok((plan, files))
    }

    fn add_file(
        &self,
        plan: &mut ArchivePlan,
        parent: Option<NodeId>,
        source: &FileSource,
    ) -> Result<(), PublicShareError> {
        plan.file(
            parent,
            &source.name,
            ArchiveSource {
                object_key: source.object_key.clone(),
                provider: source.provider.clone(),
                size: source.size,
            },
        )
        .map_err(plan_error)?;
        Ok(())
    }

    /// One archive is one download against the limit, however many files it
    /// holds; it counts only when it carries a file this grant has not been
    /// counted for yet. Each such file still gets its own event, so the
    /// per-file statistics stay exact. Past the limit nothing is counted and
    /// the share is gone.
    async fn count_archive(
        &self,
        share: &ShareRow,
        grant: &str,
        files: &[String],
        kind: EventKind,
        client: &ClientMetadata,
        now: Timestamp,
    ) -> Result<(), PublicShareError> {
        if files.is_empty() {
            return Ok(());
        }
        self.pools
            .write_tx(self.clock.as_ref(), "public_shares.archive", async |tx| {
                let counted = repo::counted_files(tx.executor(), &share.id, grant).await?;
                let mut unique = HashSet::new();
                let fresh: Vec<&str> = files
                    .iter()
                    .map(String::as_str)
                    .filter(|file| !counted.contains(*file) && unique.insert(*file))
                    .collect();
                if fresh.is_empty() {
                    return Ok(());
                }
                if !repo::count_downloads(tx.executor(), &share.id, 1, now).await? {
                    return Err(PublicShareError::NotAvailable);
                }
                for file in fresh {
                    let event_id = Id::<EventMarker>::generate(self.clock.as_ref()).to_string();
                    let mut new = event(&event_id, share, kind, now, client).with_grant(grant);
                    new.file = Some(file);
                    repo::insert_event(tx.executor(), &new).await?;
                }
                self.notify_owner(tx, share, now).await
            })
            .await
    }

    async fn count_download(
        &self,
        share: &ShareRow,
        grant: &str,
        file: &str,
        kind: EventKind,
        client: &ClientMetadata,
        now: Timestamp,
    ) -> Result<(), PublicShareError> {
        if repo::pair_counted(self.pools.reader().executor(), &share.id, grant, file).await? {
            return Ok(());
        }
        let event_id = Id::<EventMarker>::generate(self.clock.as_ref()).to_string();
        self.pools
            .write_tx(self.clock.as_ref(), "public_shares.download", async |tx| {
                if repo::pair_counted(tx.executor(), &share.id, grant, file).await? {
                    return Ok(());
                }
                if !repo::count_download(tx.executor(), &share.id, now).await? {
                    return Err(PublicShareError::NotAvailable);
                }
                let mut new = event(&event_id, share, kind, now, client).with_grant(grant);
                new.file = Some(file);
                repo::insert_event(tx.executor(), &new).await?;
                self.notify_owner(tx, share, now).await
            })
            .await
    }

    /// Mails the owner about downloads through the link when the share asks
    /// for it, at most once per [`NOTIFY_INTERVAL`]; the next mail lists
    /// every file downloaded since the last one. Never the visitor's address.
    async fn notify_owner(
        &self,
        tx: &mut WriteTx<'_>,
        share: &ShareRow,
        now: Timestamp,
    ) -> Result<(), PublicShareError> {
        if !share.notify_downloads {
            return Ok(());
        }
        let last = repo::owner_notified_at(tx.executor(), &share.id).await?;
        if last.is_some_and(|last| now.get() - last.get() < NOTIFY_INTERVAL) {
            return Ok(());
        }
        let Some(owner) = owner_contact(tx.executor(), share.owner).await? else {
            return Ok(());
        };
        let names =
            repo::downloaded_names_since(tx.executor(), &share.id, last, NOTIFY_FILE_NAMES).await?;
        let (count, max) = repo::download_state(tx.executor(), &share.id).await?;
        let downloads = max.map_or_else(|| count.to_string(), |max| format!("{count} / {max}"));
        let link = share.name.as_deref().unwrap_or(&share.alias);
        let mail = NewMail::new(
            MailKind::ShareOwnerDownloadNotify,
            owner.recipient(),
            owner.locale,
            MailParams::ShareOwnerDownloadNotify {
                link_name: DisplayText::new(link),
                file_names: FileNames::new(names),
                downloads: DisplayText::new(&downloads),
            },
        );
        self.email.enqueue(tx, mail).await?;
        repo::set_owner_notified(tx.executor(), &share.id, now).await
    }
}

const fn plan_error(error: PlanError) -> PublicShareError {
    match error {
        PlanError::TooManyEntries { limit } => PublicShareError::ArchiveTooLarge { limit },
        PlanError::Unnameable => PublicShareError::RepositoryInvariant {
            column: "archive_name",
        },
    }
}

fn event<'a>(
    id: &'a str,
    share: &'a ShareRow,
    kind: EventKind,
    at: Timestamp,
    client: &'a ClientMetadata,
) -> NewEvent<'a> {
    NewEvent {
        id,
        share: &share.id,
        at,
        kind,
        grant: None,
        file: None,
        ip: client.client_ip(),
        user_agent: client.user_agent(),
        request_id: client.request_id(),
    }
}

impl<'a> NewEvent<'a> {
    const fn with_grant(mut self, grant: &'a str) -> Self {
        self.grant = Some(grant);
        self
    }
}

/// The folders from the nearest shared folder down to the listed one, or
/// `None` when the folder is not below the share or is being deleted.
fn shared_path(chain: &[ChainLink]) -> Option<Vec<PublicShareFolder>> {
    if chain.is_empty() || chain.iter().any(|link| link.deleting) {
        return None;
    }
    let root = chain.iter().position(|link| link.shared)?;
    Some(
        chain[..=root]
            .iter()
            .rev()
            .map(|link| PublicShareFolder {
                id: link.id.clone(),
                name: link.name.clone(),
            })
            .collect(),
    )
}

/// Seconds until the oldest failure in the window leaves it.
fn retry_after(oldest: Option<Timestamp>, window: Duration, now: Timestamp) -> u64 {
    let seconds = oldest
        .map(|oldest| (oldest.get() + window - now.get()).whole_seconds())
        .unwrap_or(1)
        .max(1);
    u64::try_from(seconds).unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::{shared_path, ChainLink};

    fn link(id: &str, shared: bool, deleting: bool) -> ChainLink {
        ChainLink {
            id: id.to_owned(),
            name: id.to_uppercase(),
            deleting,
            shared,
        }
    }

    #[test]
    fn unit_public_share_path_stops_at_the_nearest_shared_folder() {
        let chain = [
            link("c", false, false),
            link("b", true, false),
            link("a", true, false),
        ];
        let path = shared_path(&chain).unwrap();
        let ids: Vec<&str> = path.iter().map(|folder| folder.id.as_str()).collect();
        assert_eq!(ids, ["b", "c"]);
    }

    #[test]
    fn unit_public_share_path_refuses_unshared_and_deleting_folders() {
        assert!(shared_path(&[]).is_none());
        assert!(shared_path(&[link("a", false, false)]).is_none());
        assert!(shared_path(&[link("b", false, false), link("a", true, true)]).is_none());
    }
}
