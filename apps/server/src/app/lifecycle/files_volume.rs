//! The files volume carries a marker that ties it to one installation. A
//! volume that is not mounted, or belongs to another installation, stops the
//! start instead of running as an install whose files all went missing.

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use hmac::{Hmac, KeyInit, Mac};
use rustix::fs::{Mode, OFlags};
use rustix::io::Errno;
use sha2::Sha256;

use crate::infra::crypto::instance_key::InstanceKey;
use crate::infra::db::DbPools;

pub const STARTUP_FILES_VOLUME_MISMATCH: &str = "STARTUP_FILES_VOLUME_MISMATCH";
pub const STARTUP_FILES_VOLUME_UNUSABLE: &str = "STARTUP_FILES_VOLUME_UNUSABLE";

/// The marker file at the root of the files directory.
pub const FILES_MARKER: &str = ".palmyra-files";

const MARK_LABEL: &[u8] = b"palmyra:v1:files-volume";
const MARK_HEX_LEN: usize = 64;
const MARKER_READ_LIMIT: u64 = 128;
const MARKER_MODE: u32 = 0o640;

/// What this installation writes into the marker: a MAC of a fixed label
/// under the instance key, so it says which installation owns the volume and
/// reveals nothing about the key.
#[derive(Clone, PartialEq, Eq)]
pub struct FilesMark(String);

impl FilesMark {
    pub fn derive(key: &InstanceKey) -> Self {
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key.expose_secret())
            .unwrap_or_else(|_| unreachable!("HMAC accepts a key of any length"));
        mac.update(MARK_LABEL);
        let bytes = mac.finalize().into_bytes();
        Self(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
    }
}

impl fmt::Debug for FilesMark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FilesMark(..)")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkOrigin {
    Found,
    Written,
}

#[derive(Debug)]
pub enum FilesVolumeError {
    /// No marker, while the database lists files that should be on the volume.
    Missing {
        path: PathBuf,
        stored: i64,
    },
    /// The marker was written by another installation.
    Foreign {
        path: PathBuf,
    },
    Unreadable {
        path: PathBuf,
        source: io::Error,
    },
    Unwritable {
        path: PathBuf,
        source: io::Error,
    },
    Database(sqlx::Error),
}

impl FilesVolumeError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Missing { .. } | Self::Foreign { .. } => STARTUP_FILES_VOLUME_MISMATCH,
            Self::Unreadable { .. } | Self::Unwritable { .. } | Self::Database(_) => {
                STARTUP_FILES_VOLUME_UNUSABLE
            }
        }
    }
}

impl fmt::Display for FilesVolumeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", self.code())?;
        match self {
            Self::Missing { path, stored } => write!(
                f,
                "{} has no Palmyra marker, but the database lists {stored} stored files. The files volume is probably not mounted (check PALMYRA_FILES_DIR and the volume mount) or was emptied; Palmyra does not start without the files it lists",
                path.display()
            ),
            Self::Foreign { path } => write!(
                f,
                "{} belongs to another Palmyra installation: its marker does not match this data directory. Mount the files volume that belongs with this data directory",
                path.display()
            ),
            Self::Unreadable { path, source } => {
                write!(f, "{} cannot be read: {source}", path.display())
            }
            Self::Unwritable { path, source } => write!(
                f,
                "{} could not be created ({source}); the files directory must be writable by the Palmyra process",
                path.display()
            ),
            Self::Database(error) => {
                write!(f, "the stored files could not be counted: {error}")
            }
        }
    }
}

impl std::error::Error for FilesVolumeError {}

/// Checks that `files` holds this installation's marker. A volume without one
/// is marked only while the database lists no stored files, so a new install
/// (or one that never kept a file) starts, and a missing volume does not.
pub async fn verify(
    files: &Path,
    mark: &FilesMark,
    pools: &DbPools,
) -> Result<MarkOrigin, FilesVolumeError> {
    let marker = files.join(FILES_MARKER);
    match read_marker(&marker)? {
        Some(found) if found == mark.0 => return Ok(MarkOrigin::Found),
        Some(_) => {
            return Err(FilesVolumeError::Foreign {
                path: files.to_path_buf(),
            })
        }
        None => {}
    }
    let stored = stored_files(pools)
        .await
        .map_err(FilesVolumeError::Database)?;
    if stored > 0 {
        return Err(FilesVolumeError::Missing {
            path: files.to_path_buf(),
            stored,
        });
    }
    write_marker(files, &marker, mark)?;
    Ok(MarkOrigin::Written)
}

async fn stored_files(pools: &DbPools) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM storage_objects
         WHERE provider = 'local' AND state <> 'deleted' AND object_key LIKE 'objects/%'",
    )
    .fetch_one(pools.reader().executor())
    .await
}

fn read_marker(path: &Path) -> Result<Option<String>, FilesVolumeError> {
    let unreadable = |source: io::Error| FilesVolumeError::Unreadable {
        path: path.to_path_buf(),
        source,
    };
    let fd = match rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(Errno::NOENT) => return Ok(None),
        Err(errno) => return Err(unreadable(errno.into())),
    };
    let file = File::from(fd);
    let mut bytes = Vec::new();
    let read = file.take(MARKER_READ_LIMIT).read_to_end(&mut bytes);
    read.map_err(unreadable)?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(Some(text.trim().to_owned()))
}

fn write_marker(dir: &Path, path: &Path, mark: &FilesMark) -> Result<(), FilesVolumeError> {
    let unwritable = |source: io::Error| FilesVolumeError::Unwritable {
        path: path.to_path_buf(),
        source,
    };
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(MARKER_MODE)
        .open(path)
        .map_err(unwritable)?;
    debug_assert_eq!(mark.0.len(), MARK_HEX_LEN);
    file.write_all(format!("{}\n", mark.0).as_bytes())
        .map_err(unwritable)?;
    file.sync_all().map_err(unwritable)?;
    File::open(dir)
        .and_then(|dir| dir.sync_all())
        .map_err(unwritable)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;
    use time::macros::datetime;

    use super::{verify, FilesMark, FilesVolumeError, MarkOrigin, FILES_MARKER};
    use crate::domain::clock::TestClock;
    use crate::infra::crypto::instance_key::InstanceKey;
    use crate::infra::db::migrate_tests::open_pools;
    use crate::infra::db::{DbError, DbPools, MIGRATOR};
    use crate::storage::key::{KeyNamespace, ObjectKey};

    async fn database(dir: &TempDir) -> DbPools {
        let pools = open_pools(dir.path()).await;
        pools.migrate(&MIGRATOR).await.unwrap();
        pools
    }

    fn mark(dir: &TempDir) -> FilesMark {
        let (key, _) = InstanceKey::load_or_create(dir.path()).unwrap();
        FilesMark::derive(&key)
    }

    async fn store_one_file(pools: &DbPools) {
        let clock = TestClock::new(datetime!(2026-12-16 12:00 UTC));
        let key = ObjectKey::allocate(KeyNamespace::Objects);
        pools
            .write_tx(&clock, "test.seed_storage_object", async |tx| {
                sqlx::query(
                    "INSERT INTO storage_objects
                        (id, object_key, provider, size_bytes, state, refcount,
                         created_at, updated_at, finalized_at)
                     VALUES ('0192f3a0-0000-7000-8000-000000000001', ?1, 'local', 1, 'active', 1, ?2, ?2, ?2)",
                )
                .bind(key.as_str())
                .bind("2026-12-16T12:00:00Z")
                .execute(tx.executor())
                .await?;
                Ok::<(), DbError>(())
            })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn unit_files_volume_new_install_is_marked_then_found() {
        let data = TempDir::new().unwrap();
        let files = TempDir::new().unwrap();
        let pools = database(&data).await;
        let mark = mark(&data);

        let first = verify(files.path(), &mark, &pools).await.unwrap();
        let second = verify(files.path(), &mark, &pools).await.unwrap();

        assert_eq!(first, MarkOrigin::Written);
        assert_eq!(second, MarkOrigin::Found);
        let marker = fs::metadata(files.path().join(FILES_MARKER)).unwrap();
        assert_eq!(marker.len(), 65);
    }

    #[tokio::test]
    async fn unit_files_volume_without_marker_is_refused_when_files_are_listed() {
        let data = TempDir::new().unwrap();
        let files = TempDir::new().unwrap();
        let pools = database(&data).await;
        store_one_file(&pools).await;

        let error = verify(files.path(), &mark(&data), &pools)
            .await
            .unwrap_err();

        assert!(matches!(error, FilesVolumeError::Missing { stored: 1, .. }));
        assert!(error
            .to_string()
            .starts_with("STARTUP_FILES_VOLUME_MISMATCH: "));
        assert!(error.to_string().contains("not mounted"));
        assert!(!files.path().join(FILES_MARKER).exists());
    }

    #[tokio::test]
    async fn unit_files_volume_of_another_installation_is_refused() {
        let data = TempDir::new().unwrap();
        let other = TempDir::new().unwrap();
        let files = TempDir::new().unwrap();
        let pools = database(&data).await;
        verify(files.path(), &mark(&other), &pools).await.unwrap();

        let error = verify(files.path(), &mark(&data), &pools)
            .await
            .unwrap_err();

        assert!(matches!(error, FilesVolumeError::Foreign { .. }));
        assert!(error.to_string().contains("another Palmyra installation"));
    }

    #[test]
    fn unit_files_mark_depends_on_the_key_and_hides_it() {
        let one = TempDir::new().unwrap();
        let two = TempDir::new().unwrap();

        assert_eq!(mark(&one), mark(&one));
        assert_ne!(mark(&one), mark(&two));
        assert_eq!(format!("{:?}", mark(&one)), "FilesMark(..)");
    }
}
