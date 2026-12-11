//! Streams stored files as one ZIP64 STORE archive. The caller decides what
//! goes in and under which names; this module names entries safely, sizes the
//! archive exactly up front and reads each file from storage only when its
//! turn comes, under one download permit and the usual idle timeout.

use std::io;
use std::sync::Arc;

use axum::body::{Body, Bytes};
use futures_util::{stream, StreamExt};
use tokio::sync::OwnedSemaphorePermit;
use tokio_util::io::{ReaderStream, StreamReader};

use super::error::DownloadError;
use super::model::CHUNK_BYTES;
use super::service::DownloadService;
use super::stream::ContentStream;
use super::zip::{
    ArchiveNamer, ArchiveSizer, EntryKind, EntryShape, NodeId, TrailerProgress, ZipEncoder,
    ZipEntry,
};
use crate::storage::key::ObjectKey;
use crate::storage::provider::{ObjectBody, StorageProvider};

/// Central directory bytes emitted per poll once every entry is written.
const TRAILER_BUDGET: usize = 64 * 1024;

/// Where the bytes of one archived file live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveSource {
    pub object_key: String,
    pub provider: String,
    pub size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanError {
    /// The archive would hold more entries than the configured maximum.
    TooManyEntries { limit: u32 },
    /// A name could not be placed (nesting or disambiguation exhausted).
    Unnameable,
}

#[derive(Debug)]
struct Planned {
    entry: ZipEntry,
    source: Option<ArchiveSource>,
}

/// The entries of one archive, in emission order, with names that are safe
/// to extract: no `..`, no absolute paths, no backslashes, collisions within
/// a directory renamed deterministically (`name (1).ext`).
#[derive(Debug)]
pub struct ArchivePlan {
    namer: ArchiveNamer,
    entries: Vec<Planned>,
    max_entries: u32,
}

impl ArchivePlan {
    pub fn new(max_entries: u32) -> Self {
        Self {
            namer: ArchiveNamer::new(),
            entries: Vec::new(),
            max_entries,
        }
    }

    pub fn directory(&mut self, parent: Option<NodeId>, name: &str) -> Result<NodeId, PlanError> {
        self.push(parent, name, None)
    }

    pub fn file(
        &mut self,
        parent: Option<NodeId>,
        name: &str,
        source: ArchiveSource,
    ) -> Result<NodeId, PlanError> {
        self.push(parent, name, Some(source))
    }

    fn push(
        &mut self,
        parent: Option<NodeId>,
        name: &str,
        source: Option<ArchiveSource>,
    ) -> Result<NodeId, PlanError> {
        if self.entries.len() >= usize::try_from(self.max_entries).unwrap_or(usize::MAX) {
            return Err(PlanError::TooManyEntries {
                limit: self.max_entries,
            });
        }
        let kind = if source.is_some() {
            EntryKind::File
        } else {
            EntryKind::Directory
        };
        let resolved = self
            .namer
            .allocate(parent, name, kind)
            .map_err(|_| PlanError::Unnameable)?;
        let entry = match &source {
            Some(source) => ZipEntry::file(&resolved.path, source.size),
            None => ZipEntry::directory(&resolved.path),
        }
        .map_err(|_| PlanError::Unnameable)?;
        self.entries.push(Planned { entry, source });
        Ok(resolved.id)
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    pub fn names(&self) -> Vec<&str> {
        self.entries
            .iter()
            .map(|planned| planned.entry.name())
            .collect()
    }
}

struct Step {
    entry: ZipEntry,
    key: Option<ObjectKey>,
}

/// An archive whose length is known and whose download permit is held.
pub struct PreparedArchive {
    length: u64,
    writer: Writer,
    permit: OwnedSemaphorePermit,
}

impl PreparedArchive {
    pub const fn length(&self) -> u64 {
        self.length
    }

    pub fn into_body(self, request_id: Option<&str>) -> Body {
        let stream = stream::unfold(self.writer, |mut writer| async move {
            let item = writer.step().await?;
            Some((item, writer))
        });
        let reader: ObjectBody = Box::pin(StreamReader::new(stream));
        ContentStream::new(reader, self.length, self.permit)
            .with_request_id(request_id)
            .into_body()
    }
}

impl DownloadService {
    /// Checks every source against the configured storage, sizes the archive
    /// and takes a download permit. Nothing is read from storage yet.
    pub async fn prepare_archive(
        &self,
        plan: ArchivePlan,
    ) -> Result<PreparedArchive, DownloadError> {
        let storage = self.storage();
        let configured = storage.describe().provider.as_str();
        let mut sizer = ArchiveSizer::new();
        let mut steps = Vec::with_capacity(plan.entries.len());
        for planned in plan.entries {
            let key = match planned.source {
                Some(source) => {
                    if source.provider != configured {
                        return Err(DownloadError::ProviderMismatch {
                            recorded: source.provider,
                            configured,
                        });
                    }
                    Some(ObjectKey::parse(&source.object_key).map_err(|_| {
                        DownloadError::CorruptRecord {
                            column: "object_key",
                        }
                    })?)
                }
                None => None,
            };
            sizer
                .push(EntryShape::from(&planned.entry))
                .map_err(|_| DownloadError::CorruptRecord { column: "archive" })?;
            steps.push(Step {
                entry: planned.entry,
                key,
            });
        }
        let length = sizer
            .finish()
            .map_err(|_| DownloadError::CorruptRecord { column: "archive" })?
            .total_len;
        let permit = self.permits().acquire().await?;
        Ok(PreparedArchive {
            length,
            writer: Writer {
                storage,
                steps: steps.into_iter(),
                encoder: ZipEncoder::new(),
                payload: None,
                trailer_done: false,
                finished: false,
            },
            permit,
        })
    }
}

struct Writer {
    storage: Arc<dyn StorageProvider>,
    steps: std::vec::IntoIter<Step>,
    encoder: ZipEncoder,
    payload: Option<ReaderStream<ObjectBody>>,
    trailer_done: bool,
    finished: bool,
}

impl Writer {
    async fn step(&mut self) -> Option<Result<Bytes, io::Error>> {
        if self.finished {
            return None;
        }
        match self.advance().await {
            Ok(Some(bytes)) => Some(Ok(bytes)),
            Ok(None) => {
                self.finished = true;
                None
            }
            Err(error) => {
                self.finished = true;
                Some(Err(error))
            }
        }
    }

    async fn advance(&mut self) -> Result<Option<Bytes>, io::Error> {
        if let Some(payload) = self.payload.as_mut() {
            if let Some(chunk) = payload.next().await {
                let chunk = chunk?;
                self.encoder.observe_payload(&chunk).map_err(broken)?;
                return Ok(Some(chunk));
            }
            self.payload = None;
            let mut out = Vec::new();
            self.encoder.end_entry(&mut out).map_err(broken)?;
            return Ok(Some(Bytes::from(out)));
        }
        if let Some(step) = self.steps.next() {
            let mut out = Vec::new();
            self.encoder
                .begin_entry(&step.entry, &mut out)
                .map_err(broken)?;
            match step.key {
                Some(key) if step.entry.size() > 0 => {
                    let (stat, body) = self.storage.open_read(&key).await.map_err(|_| {
                        tracing::warn!(
                            kind = "archive_source_failed",
                            "a file of an archive could not be opened"
                        );
                        io::Error::other("archive source could not be opened")
                    })?;
                    if stat.size != step.entry.size() {
                        tracing::warn!(
                            kind = "archive_source_size_mismatch",
                            "a file of an archive does not have its recorded size"
                        );
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "archive source size mismatch",
                        ));
                    }
                    self.payload = Some(ReaderStream::with_capacity(body, CHUNK_BYTES));
                }
                _ => self.encoder.end_entry(&mut out).map_err(broken)?,
            }
            return Ok(Some(Bytes::from(out)));
        }
        if self.trailer_done {
            return Ok(None);
        }
        let mut out = Vec::new();
        if let TrailerProgress::Complete(_) = self
            .encoder
            .emit_trailer(&mut out, TRAILER_BUDGET)
            .map_err(broken)?
        {
            self.trailer_done = true;
        }
        Ok(Some(Bytes::from(out)))
    }
}

fn broken(error: super::zip::FormatError) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

#[cfg(test)]
mod tests {
    use super::{ArchivePlan, ArchiveSource, PlanError};

    fn source(size: u64) -> ArchiveSource {
        ArchiveSource {
            object_key: "objects/00/00/0".to_owned(),
            provider: "local".to_owned(),
            size,
        }
    }

    #[test]
    fn unit_archive_plan_sanitizes_and_dedupes_names() {
        let mut plan = ArchivePlan::new(100);
        let root = plan.directory(None, "../Photos").unwrap();
        plan.file(Some(root), "a/b.txt", source(1)).unwrap();
        plan.file(Some(root), "a\\b.txt", source(1)).unwrap();
        plan.file(Some(root), "Report.txt", source(1)).unwrap();
        plan.file(Some(root), "report.txt", source(1)).unwrap();
        plan.file(Some(root), "..", source(1)).unwrap();
        plan.file(None, "/etc/passwd", source(1)).unwrap();
        plan.file(None, "C:\\boot.ini", source(1)).unwrap();
        let again = plan.directory(None, "../Photos").unwrap();
        plan.file(Some(again), "Report.txt", source(1)).unwrap();
        let names = plan.names();
        assert_eq!(
            names,
            [
                ".._Photos/",
                ".._Photos/a_b.txt",
                ".._Photos/a_b (1).txt",
                ".._Photos/Report.txt",
                ".._Photos/report (1).txt",
                ".._Photos/_",
                "_etc_passwd",
                "C__boot.ini",
                ".._Photos (1)/",
                ".._Photos (1)/Report.txt",
            ]
        );
        for name in names {
            assert!(!name.starts_with('/') && !name.contains('\\'), "{name}");
            assert!(name.split('/').all(|segment| segment != ".."), "{name}");
        }
        // The same input always yields the same names.
        let mut twin = ArchivePlan::new(100);
        let root = twin.directory(None, "../Photos").unwrap();
        twin.file(Some(root), "a/b.txt", source(1)).unwrap();
        assert_eq!(twin.names(), [".._Photos/", ".._Photos/a_b.txt"]);
    }

    #[test]
    fn unit_archive_plan_enforces_the_entry_limit() {
        let mut plan = ArchivePlan::new(2);
        let root = plan.directory(None, "a").unwrap();
        plan.file(Some(root), "b", source(0)).unwrap();
        assert_eq!(
            plan.file(Some(root), "c", source(0)),
            Err(PlanError::TooManyEntries { limit: 2 })
        );
        assert_eq!(plan.len(), 2);
    }
}
