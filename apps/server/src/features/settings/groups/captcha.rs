use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{Field, Kind};
use crate::features::settings::model::{AppSettings, CaptchaChoice};

pub const PROVIDER_KEY: &str = "captcha_provider";
pub const SITE_KEY_KEY: &str = "captcha_site_key";
pub const SECRET_KEY_KEY: &str = "captcha_secret_key";
/// Set by a passed check, never by a patch.
pub const VERIFIED_KEY: &str = "captcha_verified";

const MAX_SITE_KEY_CHARS: usize = 100;

pub const FIELDS: &[Field] = &[
    Field::new("provider", PROVIDER_KEY, Kind::CaptchaProvider),
    Field::new("siteKey", SITE_KEY_KEY, Kind::CaptchaSiteKey),
    Field::new(
        "secretKey",
        SECRET_KEY_KEY,
        Kind::Secret("secretKeyConfigured"),
    ),
    Field::new("login", "captcha_login", Kind::Flag),
    Field::new("passwordReset", "captcha_password_reset", Kind::Flag),
    Field::new("receive", "captcha_receive", Kind::Flag),
    Field::new("sharePassword", "captcha_share_password", Kind::Flag),
];

/// A change of one of these needs a new check.
pub const CHECKED_KEYS: [&str; 3] = [PROVIDER_KEY, SITE_KEY_KEY, SECRET_KEY_KEY];

pub fn site_key(text: &str) -> Option<String> {
    let key = text.trim();
    let acceptable = (1..=MAX_SITE_KEY_CHARS).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    acceptable.then(|| key.to_owned())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CaptchaSettings {
    pub provider: CaptchaChoice,
    /// The public key of the widget.
    #[schema(required = true, max_length = 100)]
    pub site_key: Option<String>,
    /// Whether a secret key is stored. The key itself is write-only and never returned.
    pub secret_key_configured: bool,
    /// The sign-in form asks for the check.
    pub login: bool,
    /// The "forgot password" form asks for the check.
    pub password_reset: bool,
    /// Receive links ask for the check before an upload.
    pub receive: bool,
    /// The password of a share asks for the check.
    pub share_password: bool,
    /// The saved keys passed a check and the forms ask for it. Read-only.
    pub active: bool,
    /// The origin of the public address when it names a public domain. While
    /// this is `null` the check cannot be used. Read-only.
    #[schema(required = true)]
    pub public_origin: Option<String>,
}

impl CaptchaSettings {
    pub fn new(settings: &AppSettings, public_origin: Option<String>) -> Self {
        let captcha = &settings.captcha;
        Self {
            provider: captcha.provider,
            site_key: captcha.site_key.clone(),
            secret_key_configured: captcha.secret_key.is_some(),
            login: captcha.login,
            password_reset: captcha.password_reset,
            receive: captcha.receive,
            share_password: captcha.share_password,
            active: public_origin.is_some() && captcha.active().is_some(),
            public_origin,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaptchaPatch {
    #[schema(nullable = false)]
    pub provider: Option<CaptchaChoice>,
    /// Letters, digits, `-` and `_`, at most 100; `null` or the empty string clears it.
    #[schema(value_type = Option<String>, nullable = true, max_length = 100)]
    pub site_key: Option<Option<String>>,
    /// Write-only. Absent leaves the stored key unchanged, a string replaces it and explicit `null` clears it.
    #[schema(value_type = Option<String>, nullable = true, write_only, min_length = 1)]
    pub secret_key: Option<Option<String>>,
    #[schema(nullable = false)]
    pub login: Option<bool>,
    #[schema(nullable = false)]
    pub password_reset: Option<bool>,
    #[schema(nullable = false)]
    pub receive: Option<bool>,
    #[schema(nullable = false)]
    pub share_password: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::site_key;

    #[test]
    fn unit_site_key_is_a_bare_key() {
        assert_eq!(
            site_key(" 1x00000000000000000000AA ").as_deref(),
            Some("1x00000000000000000000AA")
        );
        for refused in ["", "a b", "\"><script>", &"a".repeat(101)] {
            assert_eq!(site_key(refused), None, "{refused}");
        }
    }
}
