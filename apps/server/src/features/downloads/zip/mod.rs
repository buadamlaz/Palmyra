mod format;
mod names;
mod size;

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
pub use format::{
    central_record_len, data_descriptor_len, local_header_len, write_central_header,
    write_data_descriptor, write_end_records, write_local_header, ArchiveSummary, Crc32,
    END_RECORDS_LEN,
};
pub use format::{FormatError, TrailerProgress, ZipEncoder, ZipEntry};
#[cfg(test)]
pub use names::{resolve_names, validate_entry_path, NameError, PathViolation, ResolvedName};
pub use names::{sanitize_segment, ArchiveNamer, NodeId};
#[cfg(test)]
pub use size::{archive_size, SizeError};
pub use size::{ArchiveSizer, EntryShape};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EntryKind {
    File,
    Directory,
}
