use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

use url::Url;

use super::error::SettingsError;
use super::network;
use crate::domain::bytes::ByteSize;
use crate::domain::locale::LocaleCode;
use crate::domain::secret::Secret;
use crate::features::email::transport::SmtpConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    General,
    Branding,
    Smtp,
    Security,
    Quotas,
    PublicLinks,
    Retention,
    Audit,
}

impl Group {
    pub const ALL: [Self; 8] = [
        Self::General,
        Self::Branding,
        Self::Smtp,
        Self::Security,
        Self::Quotas,
        Self::PublicLinks,
        Self::Retention,
        Self::Audit,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Branding => "branding",
            Self::Smtp => "smtp",
            Self::Security => "security",
            Self::Quotas => "quotas",
            Self::PublicLinks => "public_links",
            Self::Retention => "retention",
            Self::Audit => "audit",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueType {
    String,
    Integer,
    Boolean,
    Json,
    Secret,
}

impl ValueType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Integer => "integer",
            Self::Boolean => "boolean",
            Self::Json => "json",
            Self::Secret => "secret",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    SetupCompleted,
    AppName,
    AppDescription,
    DefaultLocale,
    ShowVersion,
    PoweredByVisible,
    EmailLogoEnabled,
    HomePageEnabled,
    SeoTitle,
    SeoHomeIndex,
    SeoHomeFollow,
    SeoShareIndex,
    SeoShareFollow,
    SeoVerificationCode,
    SeoAnalyticsId,
    PublicUrl,
    AllowedIps,
    LanHostnames,
    PrimaryColor,
    LogoMode,
    FaviconMode,
    LogoVersion,
    CoverVersion,
    SmtpEnabled,
    SmtpHost,
    SmtpPort,
    SmtpSecurity,
    SmtpUsername,
    SmtpPassword,
    SmtpFromName,
    SmtpFromEmail,
    SmtpAllowSelfSignedCertificate,
    SmtpNoAuth,
    PasswordMinLength,
    PublicLinkPasswordMinLength,
    MaxLoginAttempts,
    LoginLockoutMinutes,
    SessionIdleDays,
    SessionAbsoluteDays,
    RecentAuthMinutes,
    PasswordResetValidityMinutes,
    InviteValidityHours,
    TwoFactorRequired,
    TrustedDevicesEnabled,
    TrustedDeviceDurationDays,
    AuthProvidersEnabled,
    PasswordLoginEnabled,
    CaptchaProvider,
    CaptchaSiteKey,
    CaptchaSecretKey,
    CaptchaVerified,
    CaptchaLogin,
    CaptchaPasswordReset,
    CaptchaReceive,
    CaptchaSharePassword,
    DefaultUserQuotaBytes,
    MaxFileSizeBytes,
    MaxPublicLinkLifetimeDays,
    ReverseShareDefaultMaxTotalBytes,
    LinkMailEnabled,
    LinkMailInstanceHourlyLimit,
    ReceivedRetentionDays,
    AuditRetentionDays,
}

impl Slot {
    pub const fn is_nullable(self) -> bool {
        matches!(
            self,
            Self::DefaultUserQuotaBytes
                | Self::MaxFileSizeBytes
                | Self::MaxPublicLinkLifetimeDays
                | Self::ReverseShareDefaultMaxTotalBytes
                | Self::ReceivedRetentionDays
                | Self::SmtpHost
                | Self::SmtpUsername
                | Self::SmtpFromName
                | Self::SmtpFromEmail
                | Self::LogoVersion
                | Self::CoverVersion
                | Self::PublicUrl
                | Self::SeoTitle
                | Self::SeoVerificationCode
                | Self::SeoAnalyticsId
                | Self::CaptchaSiteKey
        )
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SettingSpec {
    pub key: &'static str,
    pub group: Group,
    pub value_type: ValueType,
    pub slot: Slot,
}

macro_rules! spec {
    ($key:literal, $group:ident, $value_type:ident, $slot:ident) => {
        SettingSpec {
            key: $key,
            group: Group::$group,
            value_type: ValueType::$value_type,
            slot: Slot::$slot,
        }
    };
}

pub const SETTINGS_REGISTRY: &[SettingSpec] = &[
    spec!("setup_completed", General, Boolean, SetupCompleted),
    spec!("app_name", General, String, AppName),
    spec!("app_description", General, String, AppDescription),
    spec!("default_locale", General, String, DefaultLocale),
    spec!("show_version", General, Boolean, ShowVersion),
    spec!("powered_by_visible", General, Boolean, PoweredByVisible),
    spec!("email_logo_enabled", General, Boolean, EmailLogoEnabled),
    spec!("home_page_enabled", General, Boolean, HomePageEnabled),
    spec!("seo_title", General, String, SeoTitle),
    spec!("seo_home_index", General, Boolean, SeoHomeIndex),
    spec!("seo_home_follow", General, Boolean, SeoHomeFollow),
    spec!("seo_share_index", General, Boolean, SeoShareIndex),
    spec!("seo_share_follow", General, Boolean, SeoShareFollow),
    spec!(
        "seo_verification_code",
        General,
        String,
        SeoVerificationCode
    ),
    spec!("seo_analytics_id", General, String, SeoAnalyticsId),
    spec!("public_url", General, String, PublicUrl),
    spec!("allowed_ips", General, Json, AllowedIps),
    spec!("lan_hostnames", General, Json, LanHostnames),
    spec!("primary_color", Branding, String, PrimaryColor),
    spec!("logo_mode", Branding, String, LogoMode),
    spec!("favicon_mode", Branding, String, FaviconMode),
    spec!("logo_version", Branding, String, LogoVersion),
    spec!("cover_version", Branding, String, CoverVersion),
    spec!("smtp_enabled", Smtp, Boolean, SmtpEnabled),
    spec!("smtp_host", Smtp, String, SmtpHost),
    spec!("smtp_port", Smtp, Integer, SmtpPort),
    spec!("smtp_security", Smtp, String, SmtpSecurity),
    spec!("smtp_username", Smtp, String, SmtpUsername),
    spec!("smtp_password", Smtp, Secret, SmtpPassword),
    spec!("smtp_from_name", Smtp, String, SmtpFromName),
    spec!("smtp_from_email", Smtp, String, SmtpFromEmail),
    spec!(
        "smtp_allow_self_signed_certificate",
        Smtp,
        Boolean,
        SmtpAllowSelfSignedCertificate
    ),
    spec!("smtp_no_auth", Smtp, Boolean, SmtpNoAuth),
    spec!("password_min_length", Security, Integer, PasswordMinLength),
    spec!(
        "public_link_password_min_length",
        Security,
        Integer,
        PublicLinkPasswordMinLength
    ),
    spec!("max_login_attempts", Security, Integer, MaxLoginAttempts),
    spec!(
        "login_lockout_minutes",
        Security,
        Integer,
        LoginLockoutMinutes
    ),
    spec!("session_idle_days", Security, Integer, SessionIdleDays),
    spec!(
        "session_absolute_days",
        Security,
        Integer,
        SessionAbsoluteDays
    ),
    spec!("recent_auth_minutes", Security, Integer, RecentAuthMinutes),
    spec!(
        "password_reset_validity_minutes",
        Security,
        Integer,
        PasswordResetValidityMinutes
    ),
    spec!(
        "invite_validity_hours",
        Security,
        Integer,
        InviteValidityHours
    ),
    spec!("two_factor_required", Security, Boolean, TwoFactorRequired),
    spec!(
        "trusted_devices_enabled",
        Security,
        Boolean,
        TrustedDevicesEnabled
    ),
    spec!(
        "trusted_device_duration_days",
        Security,
        Integer,
        TrustedDeviceDurationDays
    ),
    spec!(
        "auth_providers_enabled",
        Security,
        Boolean,
        AuthProvidersEnabled
    ),
    spec!(
        "password_login_enabled",
        Security,
        Boolean,
        PasswordLoginEnabled
    ),
    spec!("captcha_provider", Security, String, CaptchaProvider),
    spec!("captcha_site_key", Security, String, CaptchaSiteKey),
    spec!("captcha_secret_key", Security, Secret, CaptchaSecretKey),
    spec!("captcha_verified", Security, Boolean, CaptchaVerified),
    spec!("captcha_login", Security, Boolean, CaptchaLogin),
    spec!(
        "captcha_password_reset",
        Security,
        Boolean,
        CaptchaPasswordReset
    ),
    spec!("captcha_receive", Security, Boolean, CaptchaReceive),
    spec!(
        "captcha_share_password",
        Security,
        Boolean,
        CaptchaSharePassword
    ),
    spec!(
        "default_user_quota_bytes",
        Quotas,
        Integer,
        DefaultUserQuotaBytes
    ),
    spec!("max_file_size_bytes", Quotas, Integer, MaxFileSizeBytes),
    spec!(
        "max_public_link_lifetime_days",
        PublicLinks,
        Integer,
        MaxPublicLinkLifetimeDays
    ),
    spec!(
        "reverse_share_default_max_total_bytes",
        PublicLinks,
        Integer,
        ReverseShareDefaultMaxTotalBytes
    ),
    spec!("link_mail_enabled", PublicLinks, Boolean, LinkMailEnabled),
    spec!(
        "link_mail_instance_hourly_limit",
        PublicLinks,
        Integer,
        LinkMailInstanceHourlyLimit
    ),
    spec!(
        "received_retention_days",
        Retention,
        Integer,
        ReceivedRetentionDays
    ),
    spec!("audit_retention_days", Audit, Integer, AuditRetentionDays),
];

pub fn spec(key: &str) -> Option<&'static SettingSpec> {
    SETTINGS_REGISTRY.iter().find(|spec| spec.key == key)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetMode {
    Default,
    Custom,
    Disabled,
}

impl AssetMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Custom => "custom",
            Self::Disabled => "disabled",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "default" => Some(Self::Default),
            "custom" => Some(Self::Custom),
            "disabled" => Some(Self::Disabled),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum SmtpSecurity {
    Starttls,
    Implicit,
    None,
}

impl SmtpSecurity {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Starttls => "starttls",
            Self::Implicit => "implicit",
            Self::None => "none",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "starttls" => Some(Self::Starttls),
            "implicit" => Some(Self::Implicit),
            "none" => Some(Self::None),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SenderFieldPolicy {
    Hidden,
    Optional,
    Required,
}

impl SenderFieldPolicy {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hidden => "hidden",
            Self::Optional => "optional",
            Self::Required => "required",
        }
    }
}

#[derive(Debug)]
pub struct GeneralSettings {
    pub setup_completed: bool,
    pub app_name: String,
    pub app_description: String,
    pub default_locale: LocaleCode,
    pub show_version: bool,
    pub powered_by_visible: bool,
    /// Mails carry the site logo inline; off, they show the name only.
    pub email_logo_enabled: bool,
    /// `/` shows the public home page to visitors; off, it opens the sign-in page.
    pub home_page_enabled: bool,
    /// The administrator-chosen public origin; `None` when unset. The
    /// operator's `PALMYRA_BASE_URL` wins over it.
    pub public_url: Option<Url>,
    /// The IP addresses the instance may be opened at, as normalised CIDR
    /// ranges; empty allows every address. `PALMYRA_ALLOWED_IPS` wins over it.
    pub allowed_ips: Vec<String>,
    /// Extra local host names, normalised and unique.
    pub lan_hostnames: Vec<String>,
}

#[derive(Debug)]
pub struct BrandingSettings {
    pub primary_color: String,
    pub logo_mode: AssetMode,
    pub favicon_mode: AssetMode,
    /// Digest prefix of the uploaded logo; `None` while no upload is active.
    pub logo_version: Option<String>,
    /// Digest prefix of the uploaded link-card cover; `None` is the bundled one.
    pub cover_version: Option<String>,
}

impl BrandingSettings {
    /// The cover is either the uploaded one or the bundled one, never off.
    pub const fn cover_mode(&self) -> AssetMode {
        if self.cover_version.is_some() {
            AssetMode::Custom
        } else {
            AssetMode::Default
        }
    }
}

/// What search engines may do with the public pages, and how they are titled.
#[derive(Debug)]
pub struct SeoSettings {
    /// The page title; `None` uses the server name.
    pub title: Option<String>,
    pub home_index: bool,
    pub home_follow: bool,
    /// Open shares only: every other link page is closed to search engines.
    pub share_index: bool,
    pub share_follow: bool,
    /// The Google site verification code of the home page.
    pub verification_code: Option<String>,
    /// The Google Analytics measurement ID of the home page.
    pub analytics_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SmtpSettings {
    pub enabled: bool,
    pub host: Option<String>,
    pub port: u16,
    pub security: SmtpSecurity,
    pub username: Option<String>,
    pub password: Option<Secret<String>>,
    pub from_name: Option<String>,
    pub from_email: Option<String>,
    pub allow_self_signed_certificate: bool,
    pub no_auth: bool,
}

impl SmtpSettings {
    pub fn is_available(&self) -> bool {
        self.enabled && SmtpConfig::gap(self).is_none()
    }
}

#[derive(Debug)]
pub struct SecuritySettings {
    pub password_min_length: u32,
    pub public_link_password_min_length: u32,
    pub max_login_attempts: u32,
    pub login_lockout_minutes: u32,
    pub session_idle_days: u32,
    pub session_absolute_days: u32,
    pub recent_auth_minutes: u32,
    pub password_reset_validity_minutes: u32,
    pub invite_validity_hours: u32,
    pub two_factor_required: bool,
    pub trusted_devices_enabled: bool,
    pub trusted_device_duration_days: u32,
    pub auth_providers_enabled: bool,
    pub password_login_enabled: bool,
}

/// The service that tells people from bots on the public forms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum CaptchaProvider {
    Turnstile,
    Recaptcha,
}

impl CaptchaProvider {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Turnstile => "turnstile",
            Self::Recaptcha => "recaptcha",
        }
    }
}

/// The stored choice: one provider, or `off`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum CaptchaChoice {
    Off,
    Turnstile,
    Recaptcha,
}

impl CaptchaChoice {
    pub const fn as_str(self) -> &'static str {
        match self.provider() {
            None => "off",
            Some(provider) => provider.as_str(),
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "off" => Some(Self::Off),
            "turnstile" => Some(Self::Turnstile),
            "recaptcha" => Some(Self::Recaptcha),
            _ => None,
        }
    }

    pub const fn provider(self) -> Option<CaptchaProvider> {
        match self {
            Self::Off => None,
            Self::Turnstile => Some(CaptchaProvider::Turnstile),
            Self::Recaptcha => Some(CaptchaProvider::Recaptcha),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CaptchaSettings {
    pub provider: CaptchaChoice,
    pub site_key: Option<String>,
    pub secret_key: Option<Secret<String>>,
    /// The saved keys answered a real check. Until then nothing is asked, so
    /// wrong keys cannot lock anyone out.
    pub verified: bool,
    pub login: bool,
    pub password_reset: bool,
    pub receive: bool,
    pub share_password: bool,
}

/// A provider together with both of its keys.
#[derive(Debug, Clone, Copy)]
pub struct CaptchaKeys<'a> {
    pub provider: CaptchaProvider,
    pub site_key: &'a str,
    pub secret_key: &'a Secret<String>,
}

impl CaptchaSettings {
    pub fn keys(&self) -> Option<CaptchaKeys<'_>> {
        Some(CaptchaKeys {
            provider: self.provider.provider()?,
            site_key: self.site_key.as_deref()?,
            secret_key: self.secret_key.as_ref()?,
        })
    }

    /// The keys, once they have passed a check.
    pub fn active(&self) -> Option<CaptchaKeys<'_>> {
        self.keys().filter(|_| self.verified)
    }
}

#[derive(Debug)]
pub struct QuotaSettings {
    pub default_user_quota_bytes: Option<ByteSize>,
    pub max_file_size_bytes: Option<ByteSize>,
}

#[derive(Debug)]
pub struct PublicLinkSettings {
    pub max_public_link_lifetime_days: Option<u32>,
    /// Prefills a new upload link's total size limit; `None` is unlimited.
    pub reverse_share_default_max_total_bytes: Option<ByteSize>,
    /// Users may mail their share links and receive-link invites.
    pub link_mail_enabled: bool,
    /// Link mails the whole instance queues per rolling hour.
    pub link_mail_instance_hourly_limit: u32,
}

/// The fresh-install hourly cap on link mails of all users together.
pub const LINK_MAIL_INSTANCE_HOURLY_LIMIT: u32 = 500;

/// The fresh-install default for a new upload link's total size: 1 GiB.
pub const REVERSE_SHARE_DEFAULT_MAX_TOTAL_BYTES: ByteSize = ByteSize::from_u32(1 << 30);

#[derive(Debug)]
pub struct RetentionSettings {
    pub received_retention_days: Option<u32>,
}

#[derive(Debug)]
pub struct AuditSettings {
    pub audit_retention_days: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocumentedDefaults {
    pub reverse_share_max_file_size_bytes: Option<ByteSize>,
    pub reverse_share_max_file_count: Option<u32>,
    pub reverse_share_expiration_days: Option<u32>,
    pub reverse_share_name_field: SenderFieldPolicy,
    pub reverse_share_email_field: SenderFieldPolicy,
    pub reverse_share_description_field: SenderFieldPolicy,
    pub reverse_share_owner_notification: bool,
}

impl DocumentedDefaults {
    pub const FRESH_INSTALL: Self = Self {
        reverse_share_max_file_size_bytes: None,
        reverse_share_max_file_count: None,
        reverse_share_expiration_days: None,
        reverse_share_name_field: SenderFieldPolicy::Optional,
        reverse_share_email_field: SenderFieldPolicy::Optional,
        reverse_share_description_field: SenderFieldPolicy::Optional,
        reverse_share_owner_notification: true,
    };
}

#[derive(Debug)]
pub struct AppSettings {
    pub general: GeneralSettings,
    pub seo: SeoSettings,
    pub branding: BrandingSettings,
    pub smtp: SmtpSettings,
    pub security: SecuritySettings,
    pub captcha: CaptchaSettings,
    pub quotas: QuotaSettings,
    pub public_links: PublicLinkSettings,
    pub retention: RetentionSettings,
    pub audit: AuditSettings,
    pub documented: DocumentedDefaults,
}

impl AppSettings {
    pub fn defaults() -> Self {
        Self {
            general: GeneralSettings {
                setup_completed: false,
                app_name: "Palmyra".to_owned(),
                app_description: "Self-hosted file transfer".to_owned(),
                default_locale: LocaleCode::EnUs,
                show_version: true,
                powered_by_visible: true,
                email_logo_enabled: true,
                home_page_enabled: true,
                public_url: None,
                allowed_ips: Vec::new(),
                lan_hostnames: Vec::new(),
            },
            seo: SeoSettings {
                title: None,
                home_index: true,
                home_follow: true,
                share_index: false,
                share_follow: false,
                verification_code: None,
                analytics_id: None,
            },
            branding: BrandingSettings {
                primary_color: "#22812a".to_owned(),
                logo_mode: AssetMode::Default,
                favicon_mode: AssetMode::Default,
                logo_version: None,
                cover_version: None,
            },
            smtp: SmtpSettings {
                enabled: false,
                host: None,
                port: 587,
                security: SmtpSecurity::Starttls,
                username: None,
                password: None,
                from_name: None,
                from_email: None,
                allow_self_signed_certificate: false,
                no_auth: false,
            },
            security: SecuritySettings {
                password_min_length: 8,
                public_link_password_min_length: 8,
                max_login_attempts: 5,
                login_lockout_minutes: 10,
                session_idle_days: 7,
                session_absolute_days: 30,
                recent_auth_minutes: 5,
                password_reset_validity_minutes: 60,
                invite_validity_hours: 24,
                two_factor_required: false,
                trusted_devices_enabled: true,
                trusted_device_duration_days: 30,
                auth_providers_enabled: true,
                password_login_enabled: true,
            },
            captcha: CaptchaSettings {
                provider: CaptchaChoice::Off,
                site_key: None,
                secret_key: None,
                verified: false,
                login: true,
                password_reset: true,
                receive: true,
                share_password: false,
            },
            quotas: QuotaSettings {
                default_user_quota_bytes: None,
                max_file_size_bytes: None,
            },
            public_links: PublicLinkSettings {
                max_public_link_lifetime_days: None,
                reverse_share_default_max_total_bytes: Some(REVERSE_SHARE_DEFAULT_MAX_TOTAL_BYTES),
                link_mail_enabled: true,
                link_mail_instance_hourly_limit: LINK_MAIL_INSTANCE_HOURLY_LIMIT,
            },
            retention: RetentionSettings {
                received_retention_days: None,
            },
            audit: AuditSettings {
                audit_retention_days: 90,
            },
            documented: DocumentedDefaults::FRESH_INSTALL,
        }
    }

    pub fn setup_completed(&self) -> bool {
        self.general.setup_completed
    }

    pub fn app_name(&self) -> &str {
        &self.general.app_name
    }

    pub fn app_description(&self) -> &str {
        &self.general.app_description
    }

    pub fn default_locale(&self) -> LocaleCode {
        self.general.default_locale
    }

    pub fn smtp_password(&self) -> Option<&Secret<String>> {
        self.smtp.password.as_ref()
    }
}

pub fn apply_value(
    settings: &mut AppSettings,
    spec: &SettingSpec,
    value: &Value,
) -> Result<(), SettingsError> {
    let malformed = || SettingsError::MalformedValue {
        key: spec.key.to_owned(),
    };
    match spec.slot {
        Slot::SetupCompleted => {
            settings.general.setup_completed = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::AppName => {
            settings.general.app_name = string(value).ok_or_else(malformed)?.to_owned();
        }
        Slot::AppDescription => {
            settings.general.app_description = string(value).ok_or_else(malformed)?.to_owned();
        }
        Slot::DefaultLocale => {
            settings.general.default_locale = string(value)
                .and_then(|text| text.parse().ok())
                .ok_or_else(malformed)?;
        }
        Slot::ShowVersion => {
            settings.general.show_version = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::PoweredByVisible => {
            settings.general.powered_by_visible = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::EmailLogoEnabled => {
            settings.general.email_logo_enabled = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::HomePageEnabled => {
            settings.general.home_page_enabled = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::SeoTitle => {
            settings.seo.title = optional_string(value).ok_or_else(malformed)?;
        }
        Slot::SeoHomeIndex => {
            settings.seo.home_index = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::SeoHomeFollow => {
            settings.seo.home_follow = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::SeoShareIndex => {
            settings.seo.share_index = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::SeoShareFollow => {
            settings.seo.share_follow = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::SeoVerificationCode => {
            settings.seo.verification_code = optional_string(value).ok_or_else(malformed)?;
        }
        Slot::SeoAnalyticsId => {
            settings.seo.analytics_id = optional_string(value).ok_or_else(malformed)?;
        }
        Slot::PublicUrl => {
            settings.general.public_url = optional_string(value)
                .and_then(|stored| match stored {
                    None => Some(None),
                    Some(text) => public_url(&text).map(Some),
                })
                .ok_or_else(malformed)?;
        }
        Slot::AllowedIps => {
            settings.general.allowed_ips = allowed_ips(value).ok_or_else(malformed)?;
        }
        Slot::LanHostnames => {
            settings.general.lan_hostnames = lan_hostnames(value).ok_or_else(malformed)?;
        }
        Slot::PrimaryColor => {
            settings.branding.primary_color = string(value).ok_or_else(malformed)?.to_owned();
        }
        Slot::LogoMode => {
            settings.branding.logo_mode = string(value)
                .and_then(AssetMode::parse)
                .ok_or_else(malformed)?;
        }
        Slot::FaviconMode => {
            settings.branding.favicon_mode = string(value)
                .and_then(AssetMode::parse)
                .ok_or_else(malformed)?;
        }
        Slot::LogoVersion => {
            settings.branding.logo_version = optional_string(value)
                .filter(|version| version.as_deref().is_none_or(is_asset_version))
                .ok_or_else(malformed)?;
        }
        Slot::CoverVersion => {
            settings.branding.cover_version = optional_string(value)
                .filter(|version| version.as_deref().is_none_or(is_asset_version))
                .ok_or_else(malformed)?;
        }
        Slot::SmtpEnabled => {
            settings.smtp.enabled = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::SmtpHost => {
            settings.smtp.host = optional_string(value).ok_or_else(malformed)?;
        }
        Slot::SmtpPort => {
            settings.smtp.port =
                u16::try_from(integer(value).ok_or_else(malformed)?).map_err(|_| malformed())?;
        }
        Slot::SmtpSecurity => {
            settings.smtp.security = string(value)
                .and_then(SmtpSecurity::parse)
                .ok_or_else(malformed)?;
        }
        Slot::SmtpUsername => {
            settings.smtp.username = optional_string(value).ok_or_else(malformed)?;
        }
        Slot::SmtpPassword => return Err(malformed()),
        Slot::SmtpFromName => {
            settings.smtp.from_name = optional_string(value).ok_or_else(malformed)?;
        }
        Slot::SmtpFromEmail => {
            settings.smtp.from_email = optional_string(value).ok_or_else(malformed)?;
        }
        Slot::SmtpAllowSelfSignedCertificate => {
            settings.smtp.allow_self_signed_certificate = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::SmtpNoAuth => {
            settings.smtp.no_auth = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::PasswordMinLength => {
            settings.security.password_min_length = bounded_integer(value).ok_or_else(malformed)?;
        }
        Slot::PublicLinkPasswordMinLength => {
            settings.security.public_link_password_min_length =
                bounded_integer(value).ok_or_else(malformed)?;
        }
        Slot::MaxLoginAttempts => {
            settings.security.max_login_attempts = bounded_integer(value).ok_or_else(malformed)?;
        }
        Slot::LoginLockoutMinutes => {
            settings.security.login_lockout_minutes =
                bounded_integer(value).ok_or_else(malformed)?;
        }
        Slot::SessionIdleDays => {
            settings.security.session_idle_days = bounded_integer(value).ok_or_else(malformed)?;
        }
        Slot::SessionAbsoluteDays => {
            settings.security.session_absolute_days =
                bounded_integer(value).ok_or_else(malformed)?;
        }
        Slot::RecentAuthMinutes => {
            settings.security.recent_auth_minutes = bounded_integer(value).ok_or_else(malformed)?;
        }
        Slot::PasswordResetValidityMinutes => {
            settings.security.password_reset_validity_minutes =
                bounded_integer(value).ok_or_else(malformed)?;
        }
        Slot::InviteValidityHours => {
            settings.security.invite_validity_hours =
                bounded_integer(value).ok_or_else(malformed)?;
        }
        Slot::TwoFactorRequired => {
            settings.security.two_factor_required = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::TrustedDevicesEnabled => {
            settings.security.trusted_devices_enabled = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::TrustedDeviceDurationDays => {
            settings.security.trusted_device_duration_days =
                bounded_integer(value).ok_or_else(malformed)?;
        }
        Slot::AuthProvidersEnabled => {
            settings.security.auth_providers_enabled = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::PasswordLoginEnabled => {
            settings.security.password_login_enabled = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::CaptchaProvider => {
            settings.captcha.provider = string(value)
                .and_then(CaptchaChoice::parse)
                .ok_or_else(malformed)?;
        }
        Slot::CaptchaSiteKey => {
            settings.captcha.site_key = optional_string(value).ok_or_else(malformed)?;
        }
        Slot::CaptchaSecretKey => return Err(malformed()),
        Slot::CaptchaVerified => {
            settings.captcha.verified = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::CaptchaLogin => {
            settings.captcha.login = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::CaptchaPasswordReset => {
            settings.captcha.password_reset = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::CaptchaReceive => {
            settings.captcha.receive = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::CaptchaSharePassword => {
            settings.captcha.share_password = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::DefaultUserQuotaBytes => {
            settings.quotas.default_user_quota_bytes =
                optional_bytes(value).ok_or_else(malformed)?;
        }
        Slot::MaxFileSizeBytes => {
            settings.quotas.max_file_size_bytes = optional_bytes(value).ok_or_else(malformed)?;
        }
        Slot::MaxPublicLinkLifetimeDays => {
            settings.public_links.max_public_link_lifetime_days =
                optional_u32(value).ok_or_else(malformed)?;
        }
        Slot::ReverseShareDefaultMaxTotalBytes => {
            settings.public_links.reverse_share_default_max_total_bytes = optional_bytes(value)
                .filter(|bytes| bytes.is_none_or(|bytes| bytes.get() > 0))
                .ok_or_else(malformed)?;
        }
        Slot::LinkMailEnabled => {
            settings.public_links.link_mail_enabled = value.as_bool().ok_or_else(malformed)?;
        }
        Slot::LinkMailInstanceHourlyLimit => {
            settings.public_links.link_mail_instance_hourly_limit = bounded_integer(value)
                .filter(|limit| *limit > 0)
                .ok_or_else(malformed)?;
        }
        Slot::ReceivedRetentionDays => {
            settings.retention.received_retention_days =
                optional_u32(value).ok_or_else(malformed)?;
        }
        Slot::AuditRetentionDays => {
            settings.audit.audit_retention_days = bounded_integer(value).ok_or_else(malformed)?;
        }
    }
    Ok(())
}

/// Replaces a secret, or clears it with `None`.
pub fn apply_secret(
    settings: &mut AppSettings,
    spec: &SettingSpec,
    value: Option<Secret<String>>,
) -> Result<(), SettingsError> {
    match spec.slot {
        Slot::SmtpPassword => settings.smtp.password = value,
        Slot::CaptchaSecretKey => settings.captcha.secret_key = value,
        _ => {
            return Err(SettingsError::MalformedValue {
                key: spec.key.to_owned(),
            })
        }
    }
    Ok(())
}

// Lower-case hex only: the version is placed verbatim in public URLs.
pub fn is_asset_version(text: &str) -> bool {
    (1..=64).contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

// Only the exact normalised form is accepted back, so a value written by
// anything other than the settings patch cannot widen the public address.
fn public_url(text: &str) -> Option<Url> {
    (network::normalize_public_url(text).as_deref() == Some(text))
        .then(|| Url::parse(text).ok())
        .flatten()
}

fn allowed_ips(value: &Value) -> Option<Vec<String>> {
    let entries = value.as_array()?;
    if entries.len() > network::MAX_ALLOWED_IPS {
        return None;
    }
    let mut networks: Vec<String> = Vec::with_capacity(entries.len());
    for entry in entries {
        let text = entry.as_str()?;
        if network::normalize_allowed_network(text).map(|network| network.to_string())
            != Some(text.to_owned())
            || networks.iter().any(|known| known == text)
        {
            return None;
        }
        networks.push(text.to_owned());
    }
    Some(networks)
}

fn lan_hostnames(value: &Value) -> Option<Vec<String>> {
    let entries = value.as_array()?;
    if entries.len() > network::MAX_LAN_HOSTNAMES {
        return None;
    }
    let mut names: Vec<String> = Vec::with_capacity(entries.len());
    for entry in entries {
        let text = entry.as_str()?;
        if network::normalize_lan_hostname(text).as_deref() != Some(text)
            || names.iter().any(|name| name == text)
        {
            return None;
        }
        names.push(text.to_owned());
    }
    Some(names)
}

fn string(value: &Value) -> Option<&str> {
    value.as_str()
}

fn integer(value: &Value) -> Option<i64> {
    value.as_i64()
}

fn optional_string(value: &Value) -> Option<Option<String>> {
    if value.is_null() {
        Some(None)
    } else {
        value.as_str().map(|text| Some(text.to_owned()))
    }
}

fn bounded_integer(value: &Value) -> Option<u32> {
    value.as_i64().and_then(|number| u32::try_from(number).ok())
}

fn optional_u32(value: &Value) -> Option<Option<u32>> {
    if value.is_null() {
        Some(None)
    } else {
        bounded_integer(value).map(Some)
    }
}

fn optional_bytes(value: &Value) -> Option<Option<ByteSize>> {
    if value.is_null() {
        Some(None)
    } else {
        value
            .as_i64()
            .and_then(|number| ByteSize::try_from(number).ok())
            .map(Some)
    }
}
