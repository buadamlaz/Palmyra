use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::error::SetupError;
use crate::app::health::VERSION;
use crate::domain::email::Email;
use crate::domain::locale::LocaleCode;
use crate::domain::secret::Secret;
use crate::domain::username::Username;
use crate::features::auth::login::password_login_enabled;
use crate::features::branding::model::BrandingAsset;
use crate::features::branding::service::public_url;
use crate::features::captcha::BootstrapCaptcha;
use crate::features::identity_providers::model::IdentityProvider;
use crate::features::settings::model::AppSettings;
use crate::features::settings::network::normalize_public_url;
use crate::features::users::model::{self as users, User};
use crate::features::users::service::AccountPasswordPolicy;
use crate::infra::http::json::{JsonField, JsonKind, JsonRequest};

pub const DEFAULT_APP_DESCRIPTION: &str = "Self-hosted file transfer";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub setup_completed: bool,
    pub app_name: String,
    pub app_description: String,
    /// Versioned with `?v=` while an uploaded logo is active.
    #[schema(required = true)]
    pub logo_url: Option<String>,
    /// Versioned with `?v=` while an uploaded logo is active.
    #[schema(required = true)]
    pub favicon_url: Option<String>,
    pub primary_color: String,
    pub default_locale: &'static str,
    pub supported_locales: Vec<&'static str>,
    pub password_login_enabled: bool,
    pub providers: Vec<BootstrapProvider>,
    pub powered_by_visible: bool,
    /// `/` shows the public home page to visitors (else the sign-in page).
    pub home_page_enabled: bool,
    #[schema(required = true)]
    pub version: Option<&'static str>,
    /// The configured public address links are built from (`PALMYRA_BASE_URL`
    /// or the `publicUrl` setting), without a trailing slash; `null` when
    /// only the local default is in effect.
    #[schema(required = true, example = "https://files.example.com")]
    pub public_url: Option<String>,
    /// How this request reached the instance: `public` on the public address,
    /// `local` on `localhost`, a private IP literal or an extra local name.
    /// While a public address is configured, single sign-on is offered only
    /// on `public`, so `providers` is empty on `local`.
    pub access_scope: BootstrapAccessScope,
    /// The bot check this visitor is asked for on the public forms; `null`
    /// while it is off and for visitors who use a local address.
    #[schema(required = true)]
    pub captcha: Option<BootstrapCaptcha>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum BootstrapAccessScope {
    Public,
    Local,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapProvider {
    pub slug: String,
    pub display_name: String,
    pub icon_key: String,
    pub sort_order: i64,
}

impl From<&IdentityProvider> for BootstrapProvider {
    fn from(provider: &IdentityProvider) -> Self {
        Self {
            slug: provider.slug.clone(),
            display_name: provider.display_name.clone(),
            icon_key: provider.icon_key().to_owned(),
            sort_order: provider.sort_order,
        }
    }
}

impl Bootstrap {
    pub fn from_settings(settings: &AppSettings) -> Self {
        let branding = &settings.branding;
        Self {
            setup_completed: settings.setup_completed(),
            app_name: settings.app_name().to_owned(),
            app_description: settings.app_description().to_owned(),
            logo_url: public_url(branding, BrandingAsset::Logo),
            favicon_url: public_url(branding, BrandingAsset::Favicon),
            primary_color: branding.primary_color.clone(),
            default_locale: settings.default_locale().as_str(),
            supported_locales: LocaleCode::ALL.iter().map(|code| code.as_str()).collect(),
            password_login_enabled: password_login_enabled(settings),
            providers: Vec::new(),
            powered_by_visible: settings.general.powered_by_visible,
            home_page_enabled: settings.general.home_page_enabled,
            version: settings.general.show_version.then_some(VERSION),
            public_url: None,
            access_scope: BootstrapAccessScope::Local,
            captcha: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetupStatus {
    pub setup_completed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub password_min_length: Option<u32>,
    /// While setup is open and `PALMYRA_BASE_URL` is set: the public address
    /// it fixes. Setup shows it read-only and ignores a `publicUrl` sent.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false, example = "https://files.example.com")]
    pub locked_public_url: Option<String>,
    /// While setup is open: `setupCode` must be sent. The code is in the
    /// server log (or `PALMYRA_SETUP_CODE`). Absent once setup is done.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub setup_code_required: bool,
}

impl SetupStatus {
    pub fn from_settings(
        settings: &AppSettings,
        locked_public_url: Option<&str>,
        setup_code_required: bool,
    ) -> Self {
        if settings.setup_completed() {
            Self {
                setup_completed: true,
                password_min_length: None,
                locked_public_url: None,
                setup_code_required: false,
            }
        } else {
            Self {
                setup_completed: false,
                password_min_length: Some(
                    AccountPasswordPolicy::from_settings(settings).min_length(),
                ),
                locked_public_url: locked_public_url.map(str::to_owned),
                setup_code_required,
            }
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetupRequest {
    #[schema(example = "Palmyra")]
    pub app_name: String,
    pub first_name: String,
    pub last_name: String,
    pub username: String,
    pub email: String,
    #[schema(format = Password)]
    pub password: String,
    #[schema(example = "en-US")]
    pub locale: String,
    /// Optional public address, an origin such as `https://files.example.com`
    /// (same rules as the `network` settings group). Absent, `null` or `""`
    /// leaves it unset: the instance is then used on this network only.
    #[serde(default)]
    #[schema(example = "https://files.example.com")]
    pub public_url: Option<String>,
    /// The one-time setup code from the server log (or `PALMYRA_SETUP_CODE`),
    /// required while `setupCodeRequired` is `true`. Case, dashes and spaces
    /// do not matter.
    #[serde(default)]
    #[schema(example = "ABCD-EFGH-JKLM")]
    pub setup_code: Option<String>,
}

pub struct SetupInput {
    pub app_name: String,
    pub first_name: String,
    pub last_name: String,
    pub username: Username,
    pub email: Email,
    pub password: Secret<String>,
    pub locale: LocaleCode,
    /// Normalised to its origin.
    pub public_url: Option<String>,
    pub setup_code: Option<Secret<String>>,
}

impl JsonRequest for SetupRequest {
    const FIELDS: &'static [JsonField] = &[
        JsonField::required("appName", JsonKind::String),
        JsonField::required("firstName", JsonKind::String),
        JsonField::required("lastName", JsonKind::String),
        JsonField::required("username", JsonKind::String),
        JsonField::required("email", JsonKind::String),
        JsonField::required("password", JsonKind::String),
        JsonField::required("locale", JsonKind::String),
        JsonField::optional("publicUrl", JsonKind::String),
        JsonField::optional("setupCode", JsonKind::String),
    ];
}

impl SetupInput {
    pub fn parse(request: SetupRequest) -> Result<Self, SetupError> {
        let SetupRequest {
            app_name,
            first_name,
            last_name,
            username,
            email,
            password,
            locale,
            public_url,
            setup_code,
        } = request;
        let password = Secret::new(password);
        let setup_code = setup_code.map(Secret::new);
        let mut invalid = Vec::new();
        let app_name = display_text(&app_name, "appName", &mut invalid);
        let first_name = display_text(&first_name, "firstName", &mut invalid);
        let last_name = display_text(&last_name, "lastName", &mut invalid);
        let username = checked(Username::parse(&username).ok(), "username", &mut invalid);
        let email = checked(Email::parse(&email).ok(), "email", &mut invalid);
        let locale = checked(locale.parse().ok(), "locale", &mut invalid);
        let public_url = match public_url.as_deref() {
            None | Some("") => Some(None),
            Some(text) => checked(normalize_public_url(text), "publicUrl", &mut invalid).map(Some),
        };
        match (
            app_name, first_name, last_name, username, email, locale, public_url,
        ) {
            (
                Some(app_name),
                Some(first_name),
                Some(last_name),
                Some(username),
                Some(email),
                Some(locale),
                Some(public_url),
            ) if invalid.is_empty() => Ok(Self {
                app_name,
                first_name,
                last_name,
                username,
                email,
                password,
                locale,
                public_url,
                setup_code,
            }),
            _ => Err(SetupError::Invalid { fields: invalid }),
        }
    }
}

fn display_text(
    input: &str,
    field: &'static str,
    invalid: &mut Vec<&'static str>,
) -> Option<String> {
    checked(users::display_text(input), field, invalid)
}

fn checked<T>(
    parsed: Option<T>,
    field: &'static str,
    invalid: &mut Vec<&'static str>,
) -> Option<T> {
    if parsed.is_none() {
        invalid.push(field);
    }
    parsed
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetupUser {
    pub id: String,
    pub username: String,
    pub email: String,
    #[schema(example = "admin")]
    pub role: &'static str,
    pub is_active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetupResponse {
    pub user: SetupUser,
    pub must_change_password: bool,
}

impl SetupResponse {
    pub fn from_user(user: &User) -> Self {
        Self {
            user: SetupUser {
                id: user.id.to_string(),
                username: user.username.clone(),
                email: user.email.clone(),
                role: user.role.as_str(),
                is_active: user.is_active,
            },
            must_change_password: user.must_change_password,
        }
    }
}
