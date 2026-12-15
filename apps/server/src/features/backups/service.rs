use std::fmt;
use std::fs::File;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Mutex;

use super::model::{
    BackupFrequency, BackupOverview, BackupSchedule, BackupView, MAX_KEEP_COUNT, MIN_KEEP_COUNT,
};
use super::store::{self, BackupName, StoredBackup};
use crate::config::SqliteSynchronous;
use crate::domain::clock::Clock;
use crate::domain::error_code::ErrorCode;
use crate::domain::time::{InvalidTimestamp, Timestamp};
use crate::features::audit::actions::{self, ActionSpec};
use crate::features::audit::error::AuditError;
use crate::features::audit::model::{
    Actor, AuditEvent, ClientMetadata, Outcome, Target, TargetType,
};
use crate::features::audit::service::AuditService;
use crate::features::auth::sessions::AuthenticatedPrincipal;
use crate::infra::db::{DbError, DbOpenError, DbPools, SnapshotReader};
use crate::infra::http::error::ApiError;

/// An automatic backup is due a little before its full period has passed, so
/// the hourly check does not push it an hour later every time.
const DUE_SLACK: Duration = Duration::from_secs(10 * 60);

#[derive(Debug)]
pub enum BackupError {
    NotFound,
    Invalid(&'static str),
    Db(DbError),
    Io(io::Error),
    Open(DbOpenError),
    Snapshot(sqlx::Error),
    Time(InvalidTimestamp),
    Audit(AuditError),
    Task,
}

impl BackupError {
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::Invalid(_) => "invalid",
            Self::Db(_) => "db",
            Self::Io(_) => "io",
            Self::Open(_) => "open",
            Self::Snapshot(_) => "snapshot",
            Self::Time(_) => "time",
            Self::Audit(_) => "audit",
            Self::Task => "task",
        }
    }

    pub fn api_error(&self) -> ApiError {
        match self {
            Self::NotFound => ApiError::new(ErrorCode::NotFound),
            Self::Invalid(field) => ApiError::validation([*field]),
            _ => ApiError::internal(),
        }
    }
}

impl fmt::Display for BackupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("the backup does not exist"),
            Self::Invalid(field) => write!(f, "invalid {field}"),
            Self::Db(error) => write!(f, "backup database access failed: {error}"),
            Self::Io(error) => write!(f, "backup file access failed: {error}"),
            Self::Open(error) => write!(f, "opening the database snapshot failed: {error}"),
            Self::Snapshot(error) => write!(f, "the database snapshot failed: {error}"),
            Self::Time(error) => error.fmt(f),
            Self::Audit(error) => write!(f, "auditing the backup failed: {error}"),
            Self::Task => f.write_str("the backup task stopped"),
        }
    }
}

impl std::error::Error for BackupError {}

impl From<DbError> for BackupError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for BackupError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::from(error))
    }
}

impl From<io::Error> for BackupError {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::NotFound {
            Self::NotFound
        } else {
            Self::Io(error)
        }
    }
}

impl From<InvalidTimestamp> for BackupError {
    fn from(error: InvalidTimestamp) -> Self {
        Self::Time(error)
    }
}

impl From<AuditError> for BackupError {
    fn from(error: AuditError) -> Self {
        Self::Audit(error)
    }
}

/// Who asked for a backup action.
#[derive(Clone, Copy)]
pub enum Requester<'a> {
    Admin(&'a AuthenticatedPrincipal, &'a ClientMetadata),
    Schedule,
}

impl Requester<'_> {
    fn actor(&self) -> Actor {
        match self {
            Self::Admin(admin, _) => Actor::user(&admin.user_id.to_string(), &admin.username),
            Self::Schedule => Actor::system(),
        }
    }

    fn client(&self) -> ClientMetadata {
        match self {
            Self::Admin(_, client) => (*client).clone(),
            Self::Schedule => ClientMetadata::none(),
        }
    }
}

/// Backups of the database and the instance key, taken by hand from the
/// Settings page or on the automatic schedule, kept in the data directory.
#[derive(Clone)]
pub struct BackupService {
    inner: Arc<Inner>,
}

struct Inner {
    pools: DbPools,
    clock: Arc<dyn Clock>,
    audit: AuditService,
    root: PathBuf,
    synchronous: SqliteSynchronous,
    /// One backup at a time: a manual one waits for a scheduled one.
    running: Mutex<()>,
}

impl BackupService {
    pub fn new(
        pools: DbPools,
        clock: Arc<dyn Clock>,
        audit: AuditService,
        root: PathBuf,
        synchronous: SqliteSynchronous,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                pools,
                clock,
                audit,
                root,
                synchronous,
                running: Mutex::new(()),
            }),
        }
    }

    pub async fn schedule(&self) -> Result<BackupSchedule, BackupError> {
        let row: Option<(String, i64)> =
            sqlx::query_as("SELECT frequency, keep_count FROM backup_schedule WHERE id = 1")
                .fetch_optional(self.inner.pools.reader().executor())
                .await?;
        Ok(
            row.map_or_else(BackupSchedule::default, |(frequency, keep)| {
                BackupSchedule {
                    frequency: BackupFrequency::parse(&frequency).unwrap_or(BackupFrequency::Off),
                    keep_count: u32::try_from(keep)
                        .unwrap_or(MIN_KEEP_COUNT)
                        .clamp(MIN_KEEP_COUNT, MAX_KEEP_COUNT),
                }
            }),
        )
    }

    pub async fn overview(&self) -> Result<BackupOverview, BackupError> {
        let schedule = self.schedule().await?;
        let backups = self.stored().await?;
        Ok(BackupOverview {
            schedule,
            backups: backups.iter().map(view).collect::<Result<_, _>>()?,
            directory: store::directory(&self.inner.root).display().to_string(),
        })
    }

    pub async fn set_schedule(
        &self,
        admin: &AuthenticatedPrincipal,
        client: &ClientMetadata,
        next: BackupSchedule,
    ) -> Result<BackupSchedule, BackupError> {
        if !(MIN_KEEP_COUNT..=MAX_KEEP_COUNT).contains(&next.keep_count) {
            return Err(BackupError::Invalid("keepCount"));
        }
        let current = self.schedule().await?;
        if current == next {
            return Ok(current);
        }
        let at = Timestamp::try_from(self.inner.clock.now())?;
        let event = AuditEvent::new(
            actions::backup_schedule_changed(
                (current.frequency.as_str(), current.keep_count),
                (next.frequency.as_str(), next.keep_count),
            ),
            Requester::Admin(admin, client).actor(),
            Outcome::Success,
            at,
        )
        .with_target(Target::new(TargetType::System).label("backup_schedule"))
        .with_client(client.clone());
        let inner = &self.inner;
        inner
            .pools
            .write_tx(inner.clock.as_ref(), "backups.schedule", async |tx| {
                sqlx::query(
                    "UPDATE backup_schedule SET frequency = ?1, keep_count = ?2, updated_at = ?3
                     WHERE id = 1",
                )
                .bind(next.frequency.as_str())
                .bind(i64::from(next.keep_count))
                .bind(at.to_string())
                .execute(tx.executor())
                .await
                .map_err(DbError::from)?;
                inner.audit.record_in_tx(tx, &event).await?;
                Ok::<(), BackupError>(())
            })
            .await?;
        // A smaller count takes effect at once, not at the next backup.
        let _running = inner.running.lock().await;
        self.prune(next.keep_count).await?;
        Ok(next)
    }

    /// Takes a backup now: a consistent copy of the database (SQLite's
    /// `VACUUM INTO`, the server keeps serving) zipped with the instance key.
    pub async fn create(&self, requester: Requester<'_>) -> Result<BackupView, BackupError> {
        let _running = self.inner.running.lock().await;
        let backup = self
            .write_backup(matches!(requester, Requester::Schedule))
            .await?;
        self.record(
            actions::backup_created(backup.name.automatic(), backup.size_bytes),
            requester,
            &backup.name,
        )?;
        if matches!(requester, Requester::Schedule) {
            let keep = self.schedule().await?.keep_count;
            self.prune(keep).await?;
        }
        view(&backup)
    }

    /// The backup with this name, if it exists.
    pub async fn find(&self, name: &str) -> Result<StoredBackup, BackupError> {
        let name = BackupName::parse(name).ok_or(BackupError::NotFound)?;
        self.stored()
            .await?
            .into_iter()
            .find(|backup| backup.name == name)
            .ok_or(BackupError::NotFound)
    }

    /// Opens a backup for download and audits that it left the server.
    pub async fn open(
        &self,
        admin: &AuthenticatedPrincipal,
        client: &ClientMetadata,
        name: &str,
    ) -> Result<(File, u64, BackupName), BackupError> {
        let name = BackupName::parse(name).ok_or(BackupError::NotFound)?;
        let root = self.inner.root.clone();
        let opened = name.clone();
        let (file, size) = blocking(move || store::open(&root, &opened)).await??;
        self.record(
            actions::backup_downloaded(size),
            Requester::Admin(admin, client),
            &name,
        )?;
        Ok((file, size, name))
    }

    pub async fn delete(
        &self,
        admin: &AuthenticatedPrincipal,
        client: &ClientMetadata,
        name: &str,
    ) -> Result<(), BackupError> {
        let backup = self.find(name).await?;
        let _running = self.inner.running.lock().await;
        self.remove(&backup.name).await?;
        self.record(
            actions::backup_deleted(backup.name.automatic()),
            Requester::Admin(admin, client),
            &backup.name,
        )
    }

    /// The scheduled check: takes an automatic backup when the newest one is
    /// as old as the schedule's period, and keeps only the newest ones.
    pub async fn run_due(&self) -> Result<(), BackupError> {
        let schedule = self.schedule().await?;
        let Some(period) = schedule.frequency.period() else {
            return Ok(());
        };
        let newest = self
            .stored()
            .await?
            .into_iter()
            .find(|backup| backup.name.automatic())
            .map(|backup| backup.name.created());
        let now = self.inner.clock.now();
        let due = match newest {
            None => true,
            Some(at) => now - at >= period.saturating_sub(DUE_SLACK),
        };
        if due {
            self.create(Requester::Schedule).await?;
        } else {
            let _running = self.inner.running.lock().await;
            self.prune(schedule.keep_count).await?;
        }
        Ok(())
    }

    async fn stored(&self) -> Result<Vec<StoredBackup>, BackupError> {
        let root = self.inner.root.clone();
        Ok(blocking(move || store::list(&root)).await??)
    }

    async fn write_backup(&self, automatic: bool) -> Result<StoredBackup, BackupError> {
        let inner = &self.inner;
        let name = BackupName::new(inner.clock.now(), automatic);
        let root = inner.root.clone();
        let snapshot = {
            let name = name.clone();
            blocking(move || -> io::Result<PathBuf> {
                store::ensure_directory(&root)?;
                let snapshot = store::snapshot_path(&root, &name);
                match std::fs::remove_file(&snapshot) {
                    Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                    _ => Ok(snapshot),
                }
            })
            .await??
        };
        let Some(destination) = snapshot.to_str() else {
            return Err(BackupError::Io(io::Error::other(
                "the data directory is not valid UTF-8",
            )));
        };
        let reader = SnapshotReader::open(&inner.root, inner.synchronous)
            .await
            .map_err(BackupError::Open)?;
        let vacuumed = reader.vacuum_into(destination).await;
        reader.close().await;
        if let Err(error) = vacuumed {
            let _ = std::fs::remove_file(&snapshot);
            return Err(BackupError::Snapshot(error));
        }
        let root = inner.root.clone();
        let written = name.clone();
        let size_bytes =
            blocking(move || store::write_archive(&root, &written, &snapshot)).await??;
        Ok(StoredBackup { name, size_bytes })
    }

    /// Deletes the oldest automatic backups beyond `keep`. Backups taken by
    /// hand are left alone. The caller holds the running lock.
    async fn prune(&self, keep: u32) -> Result<(), BackupError> {
        let keep = usize::try_from(keep).unwrap_or(usize::MAX);
        let surplus: Vec<StoredBackup> = self
            .stored()
            .await?
            .into_iter()
            .filter(|backup| backup.name.automatic())
            .skip(keep)
            .collect();
        for backup in surplus {
            self.remove(&backup.name).await?;
            self.record(
                actions::backup_deleted(true),
                Requester::Schedule,
                &backup.name,
            )?;
        }
        Ok(())
    }

    async fn remove(&self, name: &BackupName) -> Result<(), BackupError> {
        let root = self.inner.root.clone();
        let name = name.clone();
        Ok(blocking(move || store::remove(&root, &name)).await??)
    }

    fn record(
        &self,
        spec: ActionSpec,
        requester: Requester<'_>,
        name: &BackupName,
    ) -> Result<(), BackupError> {
        let at = Timestamp::try_from(self.inner.clock.now())?;
        self.inner.audit.record_async(
            AuditEvent::new(spec, requester.actor(), Outcome::Success, at)
                .with_target(Target::new(TargetType::System).label(name.as_str()))
                .with_client(requester.client()),
        );
        Ok(())
    }

    pub fn clock(&self) -> &dyn Clock {
        self.inner.clock.as_ref()
    }

    pub fn pools(&self) -> &DbPools {
        &self.inner.pools
    }
}

fn view(backup: &StoredBackup) -> Result<BackupView, BackupError> {
    Ok(BackupView {
        name: backup.name.as_str().to_owned(),
        size_bytes: backup.size_bytes,
        created_at: Timestamp::try_from(backup.name.created())?.to_string(),
        automatic: backup.name.automatic(),
    })
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, BackupError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| BackupError::Task)
}
