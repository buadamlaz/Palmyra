//! A stored file's type comes from its name alone.
//!
//! Palmyra never reads a file's bytes to decide its type: every download is an
//! `attachment` with `X-Content-Type-Options: nosniff` and nothing is ever
//! rendered inline, so a sniffed type would protect nothing, while reading the
//! bytes costs an extra storage read per upload. The type follows the
//! extension, which is also how the recipient's operating system will open the
//! file, and it is recomputed whenever the name changes.

use std::fmt;

use mime_guess::mime::{self, Mime};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MimeSource {
    Extension,
    Fallback,
}

impl MimeSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Extension => "extension",
            Self::Fallback => "fallback",
        }
    }
}

impl fmt::Display for MimeSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedMime {
    mime_type: Mime,
    source: MimeSource,
}

impl ResolvedMime {
    pub fn essence(&self) -> &str {
        self.mime_type.essence_str()
    }

    pub fn source(&self) -> MimeSource {
        self.source
    }
}

/// The type of a file named with `normalized_extension`: the registered type
/// of the extension, or `application/octet-stream` when there is none.
pub fn resolve_mime(normalized_extension: Option<&str>) -> ResolvedMime {
    from_extension(normalized_extension).map_or(
        ResolvedMime {
            mime_type: mime::APPLICATION_OCTET_STREAM,
            source: MimeSource::Fallback,
        },
        |mime_type| ResolvedMime {
            mime_type,
            source: MimeSource::Extension,
        },
    )
}

fn from_extension(normalized_extension: Option<&str>) -> Option<Mime> {
    let extension = normalized_extension.filter(|ext| !ext.is_empty())?;
    mime_guess::from_ext(extension)
        .iter_raw()
        .find_map(conclusive)
}

const MAX_MIME_LEN: usize = 255;

fn conclusive(text: &str) -> Option<Mime> {
    if text.is_empty() || text.len() > MAX_MIME_LEN {
        return None;
    }
    let parsed: Mime = text.parse().ok()?;
    let essence: Mime = parsed.essence_str().parse().ok()?;
    let specific = !essence.type_().as_str().is_empty()
        && !essence.subtype().as_str().is_empty()
        && essence.type_() != mime::STAR
        && essence.subtype() != mime::STAR
        && essence != mime::APPLICATION_OCTET_STREAM;
    specific.then_some(essence)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolved(extension: Option<&str>) -> (String, MimeSource) {
        let result = resolve_mime(extension);
        (result.essence().to_owned(), result.source())
    }

    #[test]
    fn unit_mime_type_follows_the_extension() {
        use MimeSource::{Extension, Fallback};
        let table: &[(Option<&str>, &str, MimeSource)] = &[
            (Some("png"), "image/png", Extension),
            (Some("jpg"), "image/jpeg", Extension),
            (Some("pdf"), "application/pdf", Extension),
            (Some("zip"), "application/zip", Extension),
            (Some("mp4"), "video/mp4", Extension),
            (Some("txt"), "text/plain", Extension),
            (Some("csv"), "text/csv", Extension),
            (
                Some("xlsx"),
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                Extension,
            ),
            (None, "application/octet-stream", Fallback),
            (Some(""), "application/octet-stream", Fallback),
            (Some("bin"), "application/octet-stream", Fallback),
            (
                Some("palmyraunknownext"),
                "application/octet-stream",
                Fallback,
            ),
        ];
        for &(extension, essence, source) in table {
            assert_eq!(
                resolved(extension),
                (essence.to_owned(), source),
                "{extension:?}"
            );
        }
    }

    #[test]
    fn unit_mime_extension_lookup_is_case_insensitive() {
        for extension in ["png", "PNG", "Png"] {
            assert_eq!(
                resolved(Some(extension)),
                ("image/png".to_owned(), MimeSource::Extension)
            );
        }
    }

    /// Rows written before the type followed the name alone still carry
    /// `sniffed` or `client_hint`; the schema keeps accepting them.
    #[test]
    fn unit_mime_source_matches_schema_values() {
        let values = [MimeSource::Extension, MimeSource::Fallback].map(MimeSource::as_str);
        assert_eq!(values, ["extension", "fallback"]);
    }

    #[test]
    fn unit_mime_resolved_type_fits_column() {
        for extension in ["png", "xlsx", "docx", "pptx", "epub", "svg", "tar"] {
            assert!(
                resolve_mime(Some(extension)).essence().len() <= MAX_MIME_LEN,
                "{extension}"
            );
        }
    }
}
