use std::fmt;
use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;
use utoipa::ToSchema;

use super::address::{display, PublicAddress};
use super::groups::captcha::{self, CaptchaSettings};
use super::groups::general::GeneralSettings;
use super::groups::network::{NetworkSettings, NetworkValues, LAN_HOSTNAMES_KEY, PUBLIC_URL_KEY};
use super::groups::public_links::PublicLinkSettings;
use super::groups::quotas::QuotaSettings;
use super::groups::security::{
    SecuritySettings, AUTH_PROVIDERS_ENABLED_KEY, TWO_FACTOR_REQUIRED_KEY,
};
use super::groups::seo::SeoSettings;
use super::groups::smtp::{SmtpSettings, PASSWORD_KEY, USERNAME_KEY};
use super::groups::{parse_patch, Change, Kind, PatchError, SettingsGroup, Stored};
use super::model::{self, AppSettings};
use super::repo;
use super::service::SettingValueInput;
use super::snapshot;
use super::{SettingsError, SettingsService};
use crate::domain::clock::Clock;
use crate::domain::error_code::ErrorCode;
use crate::domain::time::{InvalidTimestamp, Timestamp};
use crate::features::audit::actions::{self, ActionSpec, Presence, SettingKey};
use crate::features::audit::error::AuditError;
use crate::features::audit::model::{
    Actor, AuditEvent, ClientMetadata, Outcome, Target, TargetType,
};
use crate::features::audit::service::AuditService;
use crate::features::auth::sessions::AuthenticatedPrincipal;
use crate::features::branding::admin::AdminBranding;
use crate::features::email::transport::SmtpConfig;
use crate::features::identity_providers::password_login::{
    assert_safe_sso_after_change, Projection, SsoGuardError,
};
use crate::infra::crypto::hkdf::KeyRing;
use crate::infra::db::{DbError, WriteTx};
use crate::infra::http::error::ApiError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct AdminSettings {
    pub general: GeneralSettings,
    pub security: SecuritySettings,
    pub quotas: QuotaSettings,
    #[serde(rename = "public-links")]
    #[schema(rename = "public-links")]
    pub public_links: PublicLinkSettings,
    pub smtp: SmtpSettings,
    pub network: NetworkSettings,
    /// Read-only here: the logo is replaced with `PUT /api/v1/admin/branding/logo`
    /// and restored with `DELETE` on the same path.
    pub branding: AdminBranding,
    pub seo: SeoSettings,
    pub captcha: CaptchaSettings,
}

#[derive(Debug)]
pub enum AdminSettingsError {
    Patch(PatchError),
    PublicUrlLocked,
    SsoGuard(SsoGuardError),
    Settings(SettingsError),
    Audit(AuditError),
    Db(DbError),
    Time(InvalidTimestamp),
}

impl AdminSettingsError {
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Patch(_) => "admin_settings_patch_rejected",
            Self::PublicUrlLocked => "admin_settings_public_url_locked",
            Self::SsoGuard(error) => error.kind(),
            Self::Settings(error) => error.kind(),
            Self::Audit(error) => error.kind(),
            Self::Db(error) => error.kind().as_str(),
            Self::Time(_) => "admin_settings_time_out_of_range",
        }
    }

    pub fn api_error(&self) -> ApiError {
        match self {
            Self::Patch(PatchError::BodyNotObject) => ApiError::validation(["body"]),
            Self::Patch(PatchError::Unknown) => ApiError::new(ErrorCode::SettingUnknown),
            Self::Patch(PatchError::Invalid { field }) => {
                ApiError::new(ErrorCode::SettingValueInvalid).with_detail("key", *field)
            }
            Self::Patch(PatchError::Incomplete { field }) => {
                ApiError::new(ErrorCode::SettingValueInvalid)
                    .with_detail("key", *field)
                    .with_detail("requiredWhenEnabled", true)
            }
            Self::Patch(PatchError::AboveCeiling { field, ceiling }) => {
                ApiError::new(ErrorCode::SettingValueInvalid)
                    .with_detail("key", *field)
                    .with_detail("max", *ceiling)
            }
            Self::Patch(PatchError::BelowFloor { field, floor }) => {
                ApiError::new(ErrorCode::SettingBelowFloor)
                    .with_detail("key", *field)
                    .with_detail("floor", *floor)
            }
            Self::PublicUrlLocked => ApiError::new(ErrorCode::PublicUrlLocked),
            Self::SsoGuard(error) => error.api_error(),
            Self::Db(error)
            | Self::Settings(SettingsError::Db(error))
            | Self::Audit(AuditError::Db(error)) => ApiError::new(error.api_code()),
            Self::Settings(_) | Self::Audit(_) | Self::Time(_) => ApiError::internal(),
        }
    }
}

impl fmt::Display for AdminSettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Patch(error) => write!(f, "the settings patch was rejected: {error:?}"),
            Self::PublicUrlLocked => {
                f.write_str("the public URL is set by PALMYRA_BASE_URL and cannot be changed")
            }
            Self::SsoGuard(error) => write!(f, "{error}"),
            Self::Settings(error) => write!(f, "settings operation failed: {error}"),
            Self::Audit(error) => write!(f, "settings audit failed: {error}"),
            Self::Db(error) => write!(f, "settings database operation failed: {error}"),
            Self::Time(error) => write!(
                f,
                "the server clock is outside the supported range: {error}"
            ),
        }
    }
}

impl std::error::Error for AdminSettingsError {}

impl From<DbError> for AdminSettingsError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<SsoGuardError> for AdminSettingsError {
    fn from(error: SsoGuardError) -> Self {
        Self::SsoGuard(error)
    }
}

impl From<SettingsError> for AdminSettingsError {
    fn from(error: SettingsError) -> Self {
        Self::Settings(error)
    }
}

impl From<AuditError> for AdminSettingsError {
    fn from(error: AuditError) -> Self {
        Self::Audit(error)
    }
}

impl From<InvalidTimestamp> for AdminSettingsError {
    fn from(error: InvalidTimestamp) -> Self {
        Self::Time(error)
    }
}

impl From<PatchError> for AdminSettingsError {
    fn from(error: PatchError) -> Self {
        Self::Patch(error)
    }
}

/// What the `network` group shows beside its stored members.
#[derive(Debug, Clone)]
pub struct NetworkContext {
    pub address: PublicAddress,
    pub trust_proxy_configured: bool,
}

#[derive(Clone)]
pub struct AdminSettingsService {
    settings: SettingsService,
    clock: Arc<dyn Clock>,
    audit: AuditService,
    address: PublicAddress,
    trust_proxy_configured: bool,
}

impl fmt::Debug for AdminSettingsService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AdminSettingsService")
            .finish_non_exhaustive()
    }
}

impl AdminSettingsService {
    pub fn new(
        settings: SettingsService,
        clock: Arc<dyn Clock>,
        audit: AuditService,
        network: NetworkContext,
    ) -> Self {
        Self {
            settings,
            clock,
            audit,
            address: network.address,
            trust_proxy_configured: network.trust_proxy_configured,
        }
    }

    pub fn all(&self) -> AdminSettings {
        let settings = self.settings.current();
        let settings = settings.as_ref();
        AdminSettings {
            general: GeneralSettings::from(settings),
            security: SecuritySettings::from(settings),
            quotas: QuotaSettings::from(settings),
            public_links: PublicLinkSettings::from(settings),
            smtp: SmtpSettings::from(settings),
            network: self.network_of(settings),
            branding: AdminBranding::from(settings),
            seo: SeoSettings::from(settings),
            captcha: self.captcha_of(settings),
        }
    }

    pub fn network(&self) -> NetworkSettings {
        self.network_of(self.settings.current().as_ref())
    }

    fn network_of(&self, settings: &AppSettings) -> NetworkSettings {
        let values = NetworkValues::from(settings);
        NetworkSettings {
            public_url: values.public_url,
            allowed_ips: if self.address.allowed_ips_locked() {
                self.address
                    .snapshot()
                    .allowed_ips
                    .iter()
                    .map(ToString::to_string)
                    .collect()
            } else {
                values.allowed_ips
            },
            lan_hostnames: values.lan_hostnames,
            public_url_locked: self.address.locked(),
            allowed_ips_locked: self.address.allowed_ips_locked(),
            effective_public_url: display(&self.address.effective()),
            trust_proxy_configured: self.trust_proxy_configured,
        }
    }

    pub fn general(&self) -> GeneralSettings {
        GeneralSettings::from(self.settings.current().as_ref())
    }

    pub fn security(&self) -> SecuritySettings {
        SecuritySettings::from(self.settings.current().as_ref())
    }

    pub fn seo(&self) -> SeoSettings {
        SeoSettings::from(self.settings.current().as_ref())
    }

    pub fn captcha(&self) -> CaptchaSettings {
        self.captcha_of(self.settings.current().as_ref())
    }

    fn captcha_of(&self, settings: &AppSettings) -> CaptchaSettings {
        let origin = self.address.public_domain().map(|url| display(&url));
        CaptchaSettings::new(settings, origin)
    }

    pub fn quotas(&self) -> QuotaSettings {
        QuotaSettings::from(self.settings.current().as_ref())
    }

    pub fn public_links(&self) -> PublicLinkSettings {
        PublicLinkSettings::from(self.settings.current().as_ref())
    }

    pub fn smtp(&self) -> SmtpSettings {
        SmtpSettings::from(self.settings.current().as_ref())
    }

    pub async fn patch(
        &self,
        group: SettingsGroup,
        body: &Value,
        admin: &AuthenticatedPrincipal,
        client: &ClientMetadata,
    ) -> Result<(), AdminSettingsError> {
        let requested = parse_patch(group, body)?;
        if requested.is_empty() {
            return Ok(());
        }
        let admin_id = admin.user_id.to_string();
        let actor = Actor::user(&admin_id, &admin.username);
        let at = Timestamp::try_from(self.clock.now())?;
        self.settings
            .update_group(group.transaction(), async |tx| {
                let rows = repo::load_all_in_tx(tx).await?;
                let keys = self.settings.keys();
                let current = snapshot::build(&rows, &keys)?;
                let view = group.view(&current);
                let effective: Vec<Transition<'_>> = requested
                    .iter()
                    .filter_map(|change| Transition::of(change, &view, &current))
                    .collect();
                if effective.is_empty() {
                    return Ok(());
                }
                if group == SettingsGroup::Smtp {
                    check_smtp_usable(&resulting(&rows, &keys, &effective)?)?;
                }
                if group == SettingsGroup::Captcha {
                    let has_domain = self.address.public_domain().is_some();
                    check_captcha_usable(&resulting(&rows, &keys, &effective)?, has_domain)?;
                    if effective.iter().any(|transition| {
                        captcha::CHECKED_KEYS.contains(&transition.change.field.key)
                    }) {
                        self.settings
                            .clear_setting(tx, captcha::VERIFIED_KEY)
                            .await?;
                    }
                }
                if group == SettingsGroup::Network {
                    self.check_network(&current, &effective)?;
                }
                let disables_providers = effective.iter().any(|transition| {
                    transition.change.field.key == AUTH_PROVIDERS_ENABLED_KEY
                        && transition.change.stored() == Stored::Flag(false)
                });
                if disables_providers {
                    assert_safe_sso_after_change(tx, Projection::disabling_providers()).await?;
                }
                let applied = Applied {
                    actor: &actor,
                    admin_id: &admin_id,
                    at,
                    client,
                };
                for transition in &effective {
                    self.apply(tx, group, transition, &applied).await?;
                }
                Ok::<(), AdminSettingsError>(())
            })
            .await
    }

    /// Switches the bot check on after its saved keys passed one. Refused
    /// when the keys were changed while the check ran.
    pub async fn activate_captcha(
        &self,
        checked: &model::CaptchaSettings,
        admin: &AuthenticatedPrincipal,
        client: &ClientMetadata,
    ) -> Result<(), AdminSettingsError> {
        let admin_id = admin.user_id.to_string();
        let at = Timestamp::try_from(self.clock.now())?;
        self.settings
            .update_group("settings.captcha.activate", async |tx| {
                let rows = repo::load_all_in_tx(tx).await?;
                let current = snapshot::build(&rows, &self.settings.keys())?.captcha;
                let unchanged = current.provider == checked.provider
                    && current.site_key == checked.site_key
                    && current.secret_key == checked.secret_key;
                if !unchanged {
                    return Err(PatchError::Invalid { field: "secretKey" }.into());
                }
                if current.verified {
                    return Ok(());
                }
                self.settings
                    .write_setting(
                        tx,
                        captcha::VERIFIED_KEY,
                        SettingValueInput::Boolean(true),
                        Some(&admin_id),
                    )
                    .await?;
                let key = SettingKey::new(captcha::VERIFIED_KEY).ok_or_else(|| {
                    SettingsError::UnknownKey {
                        key: captcha::VERIFIED_KEY.to_owned(),
                    }
                })?;
                let event = AuditEvent::new(
                    actions::security_policy_changed(
                        &key,
                        &Stored::Flag(false).audit(),
                        &Stored::Flag(true).audit(),
                    ),
                    Actor::user(&admin_id, &admin.username),
                    Outcome::Success,
                    at,
                )
                .with_target(
                    Target::new(TargetType::Setting)
                        .id(captcha::VERIFIED_KEY)
                        .label("active"),
                )
                .with_client(client.clone());
                self.audit.record_in_tx(tx, &event).await?;
                Ok::<(), AdminSettingsError>(())
            })
            .await
    }

    async fn apply(
        &self,
        tx: &mut WriteTx<'_>,
        group: SettingsGroup,
        transition: &Transition<'_>,
        applied: &Applied<'_>,
    ) -> Result<(), AdminSettingsError> {
        let change = transition.change;
        let to = change.stored();
        let secret = matches!(change.field.kind, Kind::Secret(_));
        match &to {
            Stored::Null if secret => {
                self.settings.clear_setting(tx, change.field.key).await?;
            }
            _ => {
                let input = match &to {
                    Stored::Flag(flag) => SettingValueInput::Boolean(*flag),
                    Stored::Integer(number) => SettingValueInput::Integer(*number),
                    Stored::Text(text) => SettingValueInput::String(text),
                    Stored::Secret(secret) => SettingValueInput::Secret(secret.expose_secret()),
                    Stored::List(_) | Stored::Null => SettingValueInput::Null,
                };
                let list = match &to {
                    Stored::List(entries) => Some(Value::from(entries.clone())),
                    _ => None,
                };
                let input = list.as_ref().map_or(input, SettingValueInput::Json);
                self.settings
                    .write_setting(tx, change.field.key, input, Some(applied.admin_id))
                    .await?;
            }
        }
        let key = SettingKey::new(change.field.key).ok_or(SettingsError::UnknownKey {
            key: change.field.key.to_owned(),
        })?;
        let spec = audit_spec(group, &key, transition, &to);
        let event = AuditEvent::new(spec, applied.actor.clone(), Outcome::Success, applied.at)
            .with_target(
                Target::new(TargetType::Setting)
                    .id(change.field.key)
                    .label(change.field.api),
            )
            .with_client(applied.client.clone());
        self.audit.record_in_tx(tx, &event).await?;
        Ok(())
    }
}

impl AdminSettingsService {
    // The operator's base URL wins, so the setting cannot be changed under it;
    // and a local name equal to the public host would make it both.
    fn check_network(
        &self,
        current: &AppSettings,
        effective: &[Transition<'_>],
    ) -> Result<(), AdminSettingsError> {
        let requested = |key: &str| {
            effective
                .iter()
                .find(|transition| transition.change.field.key == key)
                .map(|transition| transition.change.stored())
        };
        let public_url = requested(PUBLIC_URL_KEY);
        if public_url.is_some() && self.address.locked() {
            return Err(AdminSettingsError::PublicUrlLocked);
        }
        let public_host = if self.address.locked() {
            self.address.operator().url().host_str().map(str::to_owned)
        } else {
            match &public_url {
                Some(Stored::Text(text)) => url::Url::parse(text)
                    .ok()
                    .and_then(|url| url.host_str().map(str::to_owned)),
                Some(_) => None,
                None => current
                    .general
                    .public_url
                    .as_ref()
                    .and_then(|url| url.host_str().map(str::to_owned)),
            }
        };
        let hostnames_changed = requested(LAN_HOSTNAMES_KEY);
        let hostnames = match &hostnames_changed {
            Some(Stored::List(entries)) => entries.clone(),
            _ => current.general.lan_hostnames.clone(),
        };
        let public_host = public_host.map(|host| host.trim_end_matches('.').to_ascii_lowercase());
        if public_host.is_some_and(|host| hostnames.contains(&host)) {
            let field = if hostnames_changed.is_some() {
                "lanHostnames"
            } else {
                "publicUrl"
            };
            return Err(PatchError::Invalid { field }.into());
        }
        Ok(())
    }
}

struct Transition<'a> {
    change: &'a Change,
    from: Stored,
    secret_was_set: bool,
}

impl<'a> Transition<'a> {
    fn of(
        change: &'a Change,
        view: &serde_json::Map<String, Value>,
        current: &AppSettings,
    ) -> Option<Self> {
        if matches!(change.field.kind, Kind::Secret(_)) {
            let secret_was_set = match change.field.key {
                captcha::SECRET_KEY_KEY => current.captcha.secret_key.is_some(),
                _ => current.smtp.password.is_some(),
            };
            return (secret_was_set || change.requested != Stored::Null).then_some(Self {
                change,
                from: Stored::Null,
                secret_was_set,
            });
        }
        let previous = view.get(change.field.view_name()).unwrap_or(&Value::Null);
        (*previous != change.requested.json()).then(|| Self {
            change,
            from: change.field.storage_form(previous),
            secret_was_set: false,
        })
    }
}

/// The settings as they will be once the changes are written.
fn resulting(
    rows: &[repo::SettingRow],
    keys: &KeyRing,
    effective: &[Transition<'_>],
) -> Result<AppSettings, AdminSettingsError> {
    let mut resulting = snapshot::build(rows, keys)?;
    for transition in effective {
        let key = transition.change.field.key;
        let spec = model::spec(key).ok_or_else(|| SettingsError::UnknownKey {
            key: key.to_owned(),
        })?;
        match transition.change.stored() {
            Stored::Secret(secret) => model::apply_secret(&mut resulting, spec, Some(secret))?,
            Stored::Null if matches!(transition.change.field.kind, Kind::Secret(_)) => {
                model::apply_secret(&mut resulting, spec, None)?;
            }
            stored => model::apply_value(&mut resulting, spec, &stored.json())?,
        }
    }
    Ok(resulting)
}

fn check_captcha_usable(
    resulting: &AppSettings,
    has_domain: bool,
) -> Result<(), AdminSettingsError> {
    let captcha = &resulting.captcha;
    let missing = if captcha.provider.provider().is_none() {
        return Ok(());
    } else if !has_domain {
        return Err(PatchError::Invalid { field: "provider" }.into());
    } else if captcha.site_key.is_none() {
        "siteKey"
    } else if captcha.secret_key.is_none() {
        "secretKey"
    } else {
        return Ok(());
    };
    Err(PatchError::Incomplete { field: missing }.into())
}

fn check_smtp_usable(resulting: &AppSettings) -> Result<(), AdminSettingsError> {
    match SmtpConfig::gap(&resulting.smtp) {
        Some(gap) if resulting.smtp.enabled => {
            Err(PatchError::Incomplete { field: gap.field() }.into())
        }
        _ => Ok(()),
    }
}

struct Applied<'a> {
    actor: &'a Actor,
    admin_id: &'a str,
    at: Timestamp,
    client: &'a ClientMetadata,
}

fn audit_spec(
    group: SettingsGroup,
    key: &SettingKey,
    transition: &Transition<'_>,
    to: &Stored,
) -> ActionSpec {
    let from = &transition.from;
    match (group, key.as_str(), from, to) {
        (
            SettingsGroup::Security,
            TWO_FACTOR_REQUIRED_KEY,
            Stored::Flag(from),
            Stored::Flag(to),
        ) => actions::mandatory_2fa_policy_changed(*from, *to),
        (SettingsGroup::Security, ..) => {
            actions::security_policy_changed(key, &from.audit(), &to.audit())
        }
        (SettingsGroup::Captcha, captcha::SECRET_KEY_KEY, ..) => actions::setting_changed(
            key,
            presence(transition.secret_was_set),
            presence(matches!(to, Stored::Secret(_))),
        ),
        (SettingsGroup::Captcha, ..) => {
            actions::security_policy_changed(key, &from.audit(), &to.audit())
        }
        (SettingsGroup::Smtp, PASSWORD_KEY, ..) => actions::smtp_credential_changed(
            key,
            presence(transition.secret_was_set),
            presence(matches!(to, Stored::Secret(_))),
        ),
        (SettingsGroup::Smtp, USERNAME_KEY, ..) => actions::smtp_credential_changed(
            key,
            presence(*from != Stored::Null),
            presence(*to != Stored::Null),
        ),
        (SettingsGroup::Smtp, ..) => {
            actions::smtp_settings_changed(key, &from.audit(), &to.audit())
        }
        (SettingsGroup::Network, PUBLIC_URL_KEY, ..) => {
            actions::public_url_changed(text_of(from), text_of(to))
        }
        (SettingsGroup::Network, ..) => {
            actions::security_policy_changed(key, &from.audit(), &to.audit())
        }
        _ => actions::setting_value_changed(key, &from.audit(), &to.audit()),
    }
}

fn text_of(stored: &Stored) -> Option<&str> {
    match stored {
        Stored::Text(text) => Some(text),
        _ => None,
    }
}

const fn presence(set: bool) -> Presence {
    if set {
        Presence::Set
    } else {
        Presence::Unset
    }
}
