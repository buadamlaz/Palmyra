//! The backups folder of the data directory: one ZIP per backup, holding a
//! consistent copy of the database and the instance key that seals its
//! secrets. Everything here is blocking file work, run off the runtime.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use time::macros::format_description;
use time::{OffsetDateTime, PrimitiveDateTime, UtcOffset};

use crate::features::downloads::zip::{TrailerProgress, ZipEncoder, ZipEntry};
use crate::infra::crypto::instance_key::INSTANCE_KEY_FILE;
use crate::infra::db::DATABASE_FILE;

/// The folder under the data directory that holds the backups.
pub const BACKUP_DIR: &str = "backups";

const PREFIX: &str = "palmyra-backup-";
const SUFFIX: &str = ".zip";
const AUTOMATIC: &str = "auto";
const MANUAL: &str = "manual";
const CHUNK_BYTES: usize = 256 * 1024;
const TRAILER_BUDGET: usize = 64 * 1024;

/// A backup's file name, `palmyra-backup-<UTC time>-<auto|manual>.zip`, which
/// also tells when it was taken and whether the schedule took it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupName {
    text: String,
    created: OffsetDateTime,
    automatic: bool,
}

impl BackupName {
    pub fn new(at: OffsetDateTime, automatic: bool) -> Self {
        let at = at
            .to_offset(UtcOffset::UTC)
            .replace_nanosecond(0)
            .unwrap_or(at);
        let stamp = at
            .format(format_description!(
                "[year][month][day]T[hour][minute][second]Z"
            ))
            .unwrap_or_default();
        let kind = if automatic { AUTOMATIC } else { MANUAL };
        Self {
            text: format!("{PREFIX}{stamp}-{kind}{SUFFIX}"),
            created: at,
            automatic,
        }
    }

    /// Only names this module writes are accepted: nothing else in the folder
    /// is listed, downloaded or deleted, and no path can be named.
    pub fn parse(text: &str) -> Option<Self> {
        let body = text.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
        let (stamp, kind) = body.rsplit_once('-')?;
        let automatic = match kind {
            AUTOMATIC => true,
            MANUAL => false,
            _ => return None,
        };
        let stamp = stamp.strip_suffix('Z')?;
        let created = PrimitiveDateTime::parse(
            stamp,
            format_description!("[year][month][day]T[hour][minute][second]"),
        )
        .ok()?
        .assume_utc();
        let name = Self::new(created, automatic);
        (name.text == text).then_some(name)
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub const fn created(&self) -> OffsetDateTime {
        self.created
    }

    pub const fn automatic(&self) -> bool {
        self.automatic
    }
}

/// A backup on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredBackup {
    pub name: BackupName,
    pub size_bytes: u64,
}

pub fn directory(root: &Path) -> PathBuf {
    root.join(BACKUP_DIR)
}

/// The backups folder, created owner-only when missing.
pub fn ensure_directory(root: &Path) -> io::Result<PathBuf> {
    let path = directory(root);
    match fs::DirBuilder::new().mode(0o700).create(&path) {
        Ok(()) => Ok(path),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && path.is_dir() => Ok(path),
        Err(error) => Err(error),
    }
}

/// Every backup in the folder, newest first. A missing folder has none.
pub fn list(root: &Path) -> io::Result<Vec<StoredBackup>> {
    let entries = match fs::read_dir(directory(root)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut backups = Vec::new();
    for entry in entries {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().and_then(BackupName::parse) else {
            continue;
        };
        let metadata = entry.metadata()?;
        if metadata.is_file() {
            backups.push(StoredBackup {
                name,
                size_bytes: metadata.len(),
            });
        }
    }
    backups.sort_by(|a, b| {
        b.name
            .created()
            .cmp(&a.name.created())
            .then_with(|| b.name.as_str().cmp(a.name.as_str()))
    });
    Ok(backups)
}

/// Opens a backup for download, with its size.
pub fn open(root: &Path, name: &BackupName) -> io::Result<(File, u64)> {
    let file = File::open(directory(root).join(name.as_str()))?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    Ok((file, metadata.len()))
}

pub fn remove(root: &Path, name: &BackupName) -> io::Result<()> {
    fs::remove_file(directory(root).join(name.as_str()))
}

/// The temporary database copy for a backup in progress, next to the archive.
pub fn snapshot_path(root: &Path, name: &BackupName) -> PathBuf {
    directory(root).join(format!(".{}.db.partial", name.as_str()))
}

/// Writes the archive from a finished database snapshot and the instance key.
/// The archive appears under its final name only once complete and flushed,
/// so an interrupted backup never looks finished; the snapshot is removed.
pub fn write_archive(root: &Path, name: &BackupName, snapshot: &Path) -> io::Result<u64> {
    let folder = directory(root);
    let target = folder.join(name.as_str());
    let staging = folder.join(format!(".{}.partial", name.as_str()));
    let written =
        write_staging(&staging, snapshot, &root.join(INSTANCE_KEY_FILE)).and_then(|size| {
            if target.symlink_metadata().is_ok() {
                return Err(io::Error::from(io::ErrorKind::AlreadyExists));
            }
            fs::rename(&staging, &target)?;
            File::open(&folder)?.sync_all()?;
            Ok(size)
        });
    let _ = fs::remove_file(snapshot);
    if written.is_err() {
        let _ = fs::remove_file(&staging);
    }
    written
}

fn write_staging(staging: &Path, snapshot: &Path, key: &Path) -> io::Result<u64> {
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(staging)?;
    let mut encoder = ZipEncoder::new();
    let mut frame = Vec::with_capacity(CHUNK_BYTES);
    let mut chunk = vec![0_u8; CHUNK_BYTES];
    for (entry_name, source) in [(DATABASE_FILE, snapshot), (INSTANCE_KEY_FILE, key)] {
        let mut input = File::open(source)?;
        let size = input.metadata()?.len();
        let entry = ZipEntry::file(entry_name, size).map_err(io::Error::other)?;
        frame.clear();
        encoder
            .begin_entry(&entry, &mut frame)
            .map_err(io::Error::other)?;
        out.write_all(&frame)?;
        loop {
            let read = input.read(&mut chunk)?;
            if read == 0 {
                break;
            }
            encoder
                .observe_payload(&chunk[..read])
                .map_err(io::Error::other)?;
            out.write_all(&chunk[..read])?;
        }
        frame.clear();
        encoder.end_entry(&mut frame).map_err(io::Error::other)?;
        out.write_all(&frame)?;
    }
    loop {
        frame.clear();
        let progress = encoder
            .emit_trailer(&mut frame, TRAILER_BUDGET)
            .map_err(io::Error::other)?;
        out.write_all(&frame)?;
        if matches!(progress, TrailerProgress::Complete(_)) {
            break;
        }
    }
    out.sync_all()?;
    Ok(encoder.bytes_emitted())
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::BackupName;

    #[test]
    fn unit_backup_names_round_trip_and_refuse_anything_else() {
        let name = BackupName::new(datetime!(2026-12-15 09:30:05.123 UTC), true);
        assert_eq!(name.as_str(), "palmyra-backup-20261215T093005Z-auto.zip");
        assert_eq!(BackupName::parse(name.as_str()), Some(name.clone()));
        assert!(name.automatic());

        let manual = BackupName::new(datetime!(2026-01-02 03:04:05 UTC), false);
        assert_eq!(
            manual.as_str(),
            "palmyra-backup-20260102T030405Z-manual.zip"
        );
        assert!(!manual.automatic());

        for text in [
            "",
            "palmyra.db",
            "instance.key",
            "../palmyra-backup-20261215T093005Z-auto.zip",
            "palmyra-backup-20261215T093005Z-auto.zip/..",
            "palmyra-backup-20261215T093005Z-other.zip",
            "palmyra-backup-20261315T093005Z-auto.zip",
            "palmyra-backup-20261215T093005-auto.zip",
            ".palmyra-backup-20261215T093005Z-auto.zip.partial",
            "palmyra-backup-20261215T093005Z-auto.zip.partial",
        ] {
            assert_eq!(BackupName::parse(text), None, "{text:?}");
        }
    }
}
