//! The bot check on the public forms: Cloudflare Turnstile or Google
//! reCAPTCHA, whichever the administrator chose.
//!
//! The browser shows the provider's widget and sends its answer in a request
//! header; only this server's question to the provider decides. A provider
//! that cannot be asked refuses the form. Nothing about the visitor is sent
//! along. The check belongs to the public domain: without one it is off, and
//! visitors who use a local address of this server are not asked.

use std::sync::Arc;

use axum::extract::Request;
use http::header::{HeaderName, FORWARDED};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::domain::error_code::ErrorCode;
use crate::domain::secret::Secret;
use crate::features::identity_providers::http_client::{FormPost, ProviderHttpClient};
use crate::features::settings::model::{AppSettings, CaptchaProvider, CaptchaSettings};
use crate::features::settings::network::is_private_ip;
use crate::features::settings::SettingsHandle;
use crate::infra::http::error::ApiError;
use crate::infra::http::proxy::ResolvedClient;
use crate::infra::http::scope::{AccessScope, RequestScope};

pub const CAPTCHA_TOKEN: HeaderName = HeaderName::from_static("x-captcha-token");
const MAX_TOKEN_BYTES: usize = 8192;

const TURNSTILE_VERIFY: &str = "https://challenges.cloudflare.com/turnstile/v0/siteverify";
const RECAPTCHA_VERIFY: &str = "https://www.google.com/recaptcha/api/siteverify";

/// The headers a proxy or tunnel adds. A request that carries one did not
/// come straight from the local network, whatever its host says.
const FORWARDING_HEADERS: [HeaderName; 4] = [
    FORWARDED,
    HeaderName::from_static("x-forwarded-for"),
    HeaderName::from_static("x-real-ip"),
    HeaderName::from_static("cf-connecting-ip"),
];

/// The forms that can ask for the check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptchaForm {
    Login,
    PasswordReset,
    Receive,
    SharePassword,
}

impl CaptchaForm {
    const fn enabled(self, captcha: &CaptchaSettings) -> bool {
        match self {
            Self::Login => captcha.login,
            Self::PasswordReset => captcha.password_reset,
            Self::Receive => captcha.receive,
            Self::SharePassword => captcha.share_password,
        }
    }
}

/// What the public pages need to show the check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapCaptcha {
    pub provider: CaptchaProvider,
    pub site_key: String,
    /// The sign-in form asks for the check.
    pub login: bool,
    /// The "forgot password" form asks for the check.
    pub password_reset: bool,
    /// Receive links ask for the check before an upload.
    pub receive: bool,
    /// The password of a share asks for the check.
    pub share_password: bool,
}

impl BootstrapCaptcha {
    /// `None` while the check is off or this visitor is not asked.
    pub fn for_request(settings: &AppSettings, request: &Request) -> Option<Self> {
        let captcha = &settings.captcha;
        let keys = captcha.active()?;
        if CaptchaCheck::of(request).exempt {
            return None;
        }
        Some(Self {
            provider: keys.provider,
            site_key: keys.site_key.to_owned(),
            login: captcha.login,
            password_reset: captcha.password_reset,
            receive: captcha.receive,
            share_password: captcha.share_password,
        })
    }
}

/// What one request says about the check, read before its body is.
#[derive(Debug, Clone)]
pub struct CaptchaCheck {
    token: Option<String>,
    exempt: bool,
}

impl CaptchaCheck {
    pub fn of(request: &Request) -> Self {
        let headers = request.headers();
        let token = headers
            .get(&CAPTCHA_TOKEN)
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|token| (1..=MAX_TOKEN_BYTES).contains(&token.len()))
            .map(str::to_owned);
        let exempt = RequestScope::of(request.extensions())
            .is_some_and(|scope| !scope.has_public_domain() || on_local_network(scope, request));
        Self { token, exempt }
    }
}

// A tunnel also arrives from a private address, so the address alone proves
// nothing: the request must also use a local address of this instance.
fn on_local_network(scope: &RequestScope, request: &Request) -> bool {
    scope.access() == AccessScope::Local
        && !FORWARDING_HEADERS
            .iter()
            .any(|name| request.headers().contains_key(name))
        && request
            .extensions()
            .get::<ResolvedClient>()
            .is_some_and(|client| is_private_ip(client.ip()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckFailure {
    /// No answer, or one the provider refused.
    Failed,
    /// The provider could not be asked.
    Unavailable,
    /// The provider does not accept the stored secret key.
    SecretRefused,
}

impl CheckFailure {
    pub fn api_error(self) -> ApiError {
        ApiError::new(match self {
            Self::Failed => ErrorCode::CaptchaFailed,
            Self::Unavailable | Self::SecretRefused => ErrorCode::CaptchaUnavailable,
        })
    }
}

/// Asks a provider about one answer.
#[async_trait::async_trait]
pub trait CaptchaVerifier: Send + Sync {
    async fn verify(
        &self,
        provider: CaptchaProvider,
        secret: &Secret<String>,
        token: &str,
    ) -> Result<(), CheckFailure>;
}

#[derive(Clone)]
pub struct CaptchaService {
    settings: SettingsHandle,
    verifier: Arc<dyn CaptchaVerifier>,
}

impl CaptchaService {
    pub fn new(settings: SettingsHandle, verifier: Arc<dyn CaptchaVerifier>) -> Self {
        Self { settings, verifier }
    }

    /// Lets a form through when its check passed or it asks for none.
    pub async fn admit(&self, form: CaptchaForm, check: &CaptchaCheck) -> Result<(), ApiError> {
        let settings = self.settings.load();
        let captcha = &settings.captcha;
        let Some(keys) = captcha
            .active()
            .filter(|_| form.enabled(captcha) && !check.exempt)
        else {
            return Ok(());
        };
        self.ask(keys.provider, keys.secret_key, check)
            .await
            .map_err(CheckFailure::api_error)
    }

    /// Checks an answer with the saved keys, active or not, and returns them.
    pub async fn test_saved_keys(
        &self,
        check: &CaptchaCheck,
    ) -> Result<CaptchaSettings, CheckFailure> {
        let settings = self.settings.load();
        let keys = settings.captcha.keys().ok_or(CheckFailure::SecretRefused)?;
        self.ask(keys.provider, keys.secret_key, check).await?;
        Ok(settings.captcha.clone())
    }

    async fn ask(
        &self,
        provider: CaptchaProvider,
        secret: &Secret<String>,
        check: &CaptchaCheck,
    ) -> Result<(), CheckFailure> {
        let token = check.token.as_deref().ok_or(CheckFailure::Failed)?;
        let answer = self.verifier.verify(provider, secret, token).await;
        match answer {
            Err(CheckFailure::SecretRefused) => tracing::warn!(
                provider = provider.as_str(),
                "the bot check refused the stored secret key; save the right one in Settings > Security"
            ),
            Err(CheckFailure::Unavailable) => tracing::warn!(
                provider = provider.as_str(),
                "the bot check service did not answer"
            ),
            Ok(()) | Err(CheckFailure::Failed) => {}
        }
        answer
    }
}

/// The real providers, at their fixed addresses.
pub struct ProviderVerifier(pub ProviderHttpClient);

#[async_trait::async_trait]
impl CaptchaVerifier for ProviderVerifier {
    async fn verify(
        &self,
        provider: CaptchaProvider,
        secret: &Secret<String>,
        token: &str,
    ) -> Result<(), CheckFailure> {
        let url = match provider {
            CaptchaProvider::Turnstile => TURNSTILE_VERIFY,
            CaptchaProvider::Recaptcha => RECAPTCHA_VERIFY,
        };
        let form = FormPost {
            fields: &[("secret", secret.expose_secret()), ("response", token)],
            basic: None,
        };
        let answer = self
            .0
            .post_form(url, &form)
            .await
            .map_err(|_| CheckFailure::Unavailable)?;
        verdict(&answer.body)
    }
}

#[derive(Deserialize)]
struct SiteVerify {
    success: bool,
    #[serde(default, rename = "error-codes")]
    error_codes: Vec<String>,
}

fn verdict(body: &[u8]) -> Result<(), CheckFailure> {
    let answer: SiteVerify = serde_json::from_slice(body).map_err(|_| CheckFailure::Unavailable)?;
    if answer.success {
        return Ok(());
    }
    let reported = |code: &str| answer.error_codes.iter().any(|known| known == code);
    Err(
        if reported("invalid-input-secret") || reported("missing-input-secret") {
            CheckFailure::SecretRefused
        } else if reported("internal-error") {
            CheckFailure::Unavailable
        } else {
            CheckFailure::Failed
        },
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{verdict, CaptchaProvider, CaptchaVerifier, CheckFailure, Secret};

    pub(crate) const GOOD_TOKEN: &str = "a-person";
    pub(crate) const BAD_SECRET: &str = "not-the-secret";

    /// A provider that accepts [`GOOD_TOKEN`] and any secret but [`BAD_SECRET`].
    pub(crate) struct StubVerifier;

    #[async_trait::async_trait]
    impl CaptchaVerifier for StubVerifier {
        async fn verify(
            &self,
            _provider: CaptchaProvider,
            secret: &Secret<String>,
            token: &str,
        ) -> Result<(), CheckFailure> {
            if secret.expose_secret() == BAD_SECRET {
                Err(CheckFailure::SecretRefused)
            } else if token == GOOD_TOKEN {
                Ok(())
            } else {
                Err(CheckFailure::Failed)
            }
        }
    }

    #[test]
    fn unit_verdict_tells_a_refused_answer_from_a_broken_setup() {
        assert_eq!(verdict(br#"{"success":true}"#), Ok(()));
        for (body, expected) in [
            (
                r#"{"success":false,"error-codes":["timeout-or-duplicate"]}"#,
                CheckFailure::Failed,
            ),
            (r#"{"success":false}"#, CheckFailure::Failed),
            (
                r#"{"success":false,"error-codes":["invalid-input-secret"]}"#,
                CheckFailure::SecretRefused,
            ),
            (
                r#"{"success":false,"error-codes":["internal-error"]}"#,
                CheckFailure::Unavailable,
            ),
            ("<html>", CheckFailure::Unavailable),
        ] {
            assert_eq!(verdict(body.as_bytes()), Err(expected), "{body}");
        }
    }
}
