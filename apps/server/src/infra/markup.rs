//! Text for HTML templates.

use std::fmt;

/// Escapes the five characters that can end a text or a quoted attribute. The
/// template engine's own escape also turns `/` into `&#x2f;`, which makes
/// every address unreadable to tools that do not decode it.
pub fn write_escaped(out: &mut impl fmt::Write, text: &str) -> fmt::Result {
    let mut rest = text;
    while let Some(at) = rest.find(['&', '<', '>', '"', '\'']) {
        out.write_str(&rest[..at])?;
        out.write_str(match rest.as_bytes()[at] {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            _ => "&#x27;",
        })?;
        rest = &rest[at + 1..];
    }
    out.write_str(rest)
}

#[cfg(test)]
mod tests {
    use super::write_escaped;

    #[test]
    fn unit_write_escaped_keeps_addresses_readable() {
        let mut out = String::new();
        write_escaped(&mut out, "https://a.example/?b=1&c=\"<'>").unwrap();
        assert_eq!(out, "https://a.example/?b=1&amp;c=&quot;&lt;&#x27;&gt;");
    }
}
