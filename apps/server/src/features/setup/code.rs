//! The one-time code that guards first-run setup.
//!
//! Until setup is done the instance has no administrator, and whoever
//! finishes setup becomes one. An instance reachable from the internet
//! before its owner gets there would be anyone's. So setup also asks for a
//! code only the operator can read: printed in the server log at start
//! (it changes on every restart), or chosen in `PALMYRA_SETUP_CODE`.

use std::fmt;

use subtle::ConstantTimeEq;

use crate::domain::secret::Secret;
use crate::infra::crypto::{random_bytes, CryptoError};

/// 32 letters and digits without look-alikes (no I, O, 0 or 1): each random
/// byte masked to 5 bits picks one without bias.
const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const GROUP_LEN: usize = 4;
const GROUPS: usize = 3;

/// The shortest and longest `PALMYRA_SETUP_CODE`, counted without dashes and spaces.
pub const OPERATOR_CODE_CHARS: std::ops::RangeInclusive<usize> = 8..=64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupCodeOrigin {
    /// Generated at start and printed in the log.
    Generated,
    /// `PALMYRA_SETUP_CODE`: never printed.
    Operator,
}

#[derive(Clone)]
pub struct SetupCode {
    /// Upper-case, without dashes and spaces.
    canonical: Secret<String>,
    origin: SetupCodeOrigin,
}

impl fmt::Debug for SetupCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SetupCode(..)")
    }
}

impl SetupCode {
    /// Twelve random characters (60 bits), shown as `ABCD-EFGH-JKLM`.
    pub fn generate() -> Result<Self, CryptoError> {
        let text = random_bytes(GROUP_LEN * GROUPS)?
            .iter()
            .map(|byte| char::from(ALPHABET[usize::from(byte & 0x1f)]))
            .collect();
        Ok(Self {
            canonical: Secret::new(text),
            origin: SetupCodeOrigin::Generated,
        })
    }

    /// The operator's `PALMYRA_SETUP_CODE`, already validated by the config loader.
    pub fn from_operator(text: &str) -> Self {
        Self {
            canonical: Secret::new(canonical(text)),
            origin: SetupCodeOrigin::Operator,
        }
    }

    pub const fn origin(&self) -> SetupCodeOrigin {
        self.origin
    }

    /// Case, dashes and spaces do not matter; the comparison takes the same
    /// time wherever the typed code differs.
    pub fn matches(&self, typed: &str) -> bool {
        let typed = canonical(typed);
        bool::from(
            typed
                .as_bytes()
                .ct_eq(self.canonical.expose_secret().as_bytes()),
        )
    }

    /// The code as the log shows it, in groups of four.
    pub fn display(&self) -> String {
        self.canonical
            .expose_secret()
            .as_bytes()
            .chunks(GROUP_LEN)
            .map(|group| String::from_utf8_lossy(group).into_owned())
            .collect::<Vec<_>>()
            .join("-")
    }
}

/// Upper-case without dashes and whitespace.
pub fn canonical(text: &str) -> String {
    text.chars()
        .filter(|character| *character != '-' && !character.is_whitespace())
        .map(|character| character.to_ascii_uppercase())
        .collect()
}

/// A usable `PALMYRA_SETUP_CODE`: ASCII letters and digits (dashes and spaces
/// ignored), 8 to 64 of them.
pub fn is_operator_code(text: &str) -> bool {
    let code = canonical(text);
    OPERATOR_CODE_CHARS.contains(&code.len())
        && code.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::{is_operator_code, SetupCode, SetupCodeOrigin};

    #[test]
    fn unit_generated_code_is_twelve_unambiguous_characters_in_groups() {
        let code = SetupCode::generate().unwrap();
        let shown = code.display();
        assert_eq!(shown.len(), 14, "{shown}");
        assert_eq!(shown.matches('-').count(), 2);
        assert!(shown
            .chars()
            .filter(|character| *character != '-')
            .all(|character| "ABCDEFGHJKLMNPQRSTUVWXYZ23456789".contains(character)));
        assert_eq!(code.origin(), SetupCodeOrigin::Generated);
        assert!(code.matches(&shown));
        assert!(code.matches(&shown.to_lowercase().replace('-', " ")));
        assert_ne!(shown, SetupCode::generate().unwrap().display());
    }

    #[test]
    fn unit_a_wrong_or_partial_code_does_not_match() {
        let code = SetupCode::from_operator("home-server-2026");
        assert!(code.matches("HOMESERVER2026"));
        assert!(!code.matches("HOMESERVER202"));
        assert!(!code.matches("HOMESERVER20266"));
        assert!(!code.matches(""));
        assert_eq!(code.origin(), SetupCodeOrigin::Operator);
        assert_eq!(format!("{code:?}"), "SetupCode(..)");
    }

    #[test]
    fn unit_operator_code_rules() {
        assert!(is_operator_code("e2e-setup-code"));
        assert!(is_operator_code("ABCD EFGH"));
        assert!(!is_operator_code("short"));
        assert!(!is_operator_code("with_underscore"));
        assert!(!is_operator_code(&"a".repeat(65)));
    }
}
