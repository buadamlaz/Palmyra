pub mod captcha;
pub mod general;
pub mod network;
pub mod public_links;
pub mod quotas;
pub mod security;
pub mod seo;
pub mod smtp;

use serde_json::{Map, Value};

use super::model::{AppSettings, CaptchaChoice, SmtpSecurity};
use crate::domain::locale::LocaleCode;
use crate::domain::secret::Secret;
use crate::features::audit::actions::SettingValue;
use crate::features::settings::network::{
    normalize_allowed_network, normalize_lan_hostname, normalize_public_url, MAX_ALLOWED_IPS,
    MAX_LAN_HOSTNAMES,
};
use crate::features::users::model::display_text;

pub const MAX_DESCRIPTION_CHARS: usize = 300;
pub const MAX_SAFE_BYTES: i64 = (1 << 53) - 1;
pub const MAX_STORED_COUNT: i64 = u32::MAX as i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsGroup {
    General,
    Security,
    Quotas,
    PublicLinks,
    Smtp,
    Network,
    Seo,
    Captcha,
}

impl SettingsGroup {
    pub const ALL: [Self; 8] = [
        Self::General,
        Self::Smtp,
        Self::Security,
        Self::Quotas,
        Self::PublicLinks,
        Self::Network,
        Self::Seo,
        Self::Captcha,
    ];

    pub const fn path_name(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Security => "security",
            Self::Quotas => "quotas",
            Self::PublicLinks => "public-links",
            Self::Smtp => "smtp",
            Self::Network => "network",
            Self::Seo => "seo",
            Self::Captcha => "captcha",
        }
    }

    pub const fn transaction(self) -> &'static str {
        match self {
            Self::General => "settings.patch.general",
            Self::Security => "settings.patch.security",
            Self::Quotas => "settings.patch.quotas",
            Self::PublicLinks => "settings.patch.public_links",
            Self::Smtp => "settings.patch.smtp",
            Self::Network => "settings.patch.network",
            Self::Seo => "settings.patch.seo",
            Self::Captcha => "settings.patch.captcha",
        }
    }

    pub const fn fields(self) -> &'static [Field] {
        match self {
            Self::General => general::FIELDS,
            Self::Security => security::FIELDS,
            Self::Quotas => quotas::FIELDS,
            Self::PublicLinks => public_links::FIELDS,
            Self::Smtp => smtp::FIELDS,
            Self::Network => network::FIELDS,
            Self::Seo => seo::FIELDS,
            Self::Captcha => captcha::FIELDS,
        }
    }

    pub fn view(self, settings: &AppSettings) -> Map<String, Value> {
        let value = match self {
            Self::General => serde_json::to_value(general::GeneralSettings::from(settings)),
            Self::Security => serde_json::to_value(security::SecuritySettings::from(settings)),
            Self::Quotas => serde_json::to_value(quotas::QuotaSettings::from(settings)),
            Self::PublicLinks => {
                serde_json::to_value(public_links::PublicLinkSettings::from(settings))
            }
            Self::Smtp => serde_json::to_value(smtp::SmtpSettings::from(settings)),
            Self::Network => serde_json::to_value(network::NetworkValues::from(settings)),
            Self::Seo => serde_json::to_value(seo::SeoSettings::from(settings)),
            Self::Captcha => serde_json::to_value(captcha::CaptchaSettings::new(settings, None)),
        };
        match value {
            Ok(Value::Object(mut members)) => {
                // Read-only: no patch member writes it.
                if self == Self::Captcha {
                    members.remove("active");
                    members.remove("publicOrigin");
                }
                members
            }
            _ => Map::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Name,
    Description,
    Locale,
    Flag,
    InvertedFlag,
    Integer(Bounds),
    OptionalInteger(Bounds),
    SmtpHost,
    SmtpPort,
    SmtpSecurity,
    SmtpUsername,
    SmtpFromName,
    SmtpFromEmail,
    Secret(&'static str),
    PublicUrl,
    Hostnames,
    Networks,
    SeoTitle,
    VerificationCode,
    AnalyticsId,
    CaptchaProvider,
    CaptchaSiteKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    pub floor: i64,
    pub ceiling: i64,
}

impl Bounds {
    pub const fn new(floor: i64, ceiling: i64) -> Self {
        Self { floor, ceiling }
    }

    pub const fn unbounded_above(floor: i64) -> Self {
        Self::new(floor, MAX_STORED_COUNT)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub api: &'static str,
    pub key: &'static str,
    pub kind: Kind,
}

impl Field {
    pub const fn new(api: &'static str, key: &'static str, kind: Kind) -> Self {
        Self { api, key, kind }
    }

    pub const fn view_name(&self) -> &'static str {
        match self.kind {
            Kind::Secret(configured) => configured,
            _ => self.api,
        }
    }

    pub fn storage_form(&self, api: &Value) -> Stored {
        match api {
            Value::Bool(flag) => Stored::Flag(*flag != matches!(self.kind, Kind::InvertedFlag)),
            Value::Number(number) => number.as_i64().map_or(Stored::Null, Stored::Integer),
            Value::String(text) => Stored::Text(text.clone()),
            Value::Array(entries) => Stored::List(
                entries
                    .iter()
                    .filter_map(|entry| entry.as_str().map(str::to_owned))
                    .collect(),
            ),
            _ => Stored::Null,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stored {
    Flag(bool),
    Integer(i64),
    Text(String),
    List(Vec<String>),
    Secret(Secret<String>),
    Null,
}

impl Stored {
    pub fn json(&self) -> Value {
        match self {
            Self::Flag(flag) => Value::from(*flag),
            Self::Integer(number) => Value::from(*number),
            Self::Text(text) => Value::from(text.as_str()),
            Self::List(entries) => Value::from(entries.clone()),
            Self::Secret(_) | Self::Null => Value::Null,
        }
    }

    pub fn audit(&self) -> SettingValue {
        match self {
            Self::Flag(flag) => SettingValue::Bool(*flag),
            Self::Integer(number) => SettingValue::Integer(*number),
            Self::Text(text) => SettingValue::Text(text.clone()),
            Self::List(entries) => SettingValue::Text(entries.join(",")),
            Self::Secret(_) | Self::Null => SettingValue::Unset,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub field: &'static Field,
    pub requested: Stored,
}

impl Change {
    pub fn stored(&self) -> Stored {
        match &self.requested {
            Stored::Secret(secret) => Stored::Secret(secret.clone()),
            requested => self.field.storage_form(&requested.json()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchError {
    BodyNotObject,
    Unknown,
    Invalid { field: &'static str },
    Incomplete { field: &'static str },
    AboveCeiling { field: &'static str, ceiling: i64 },
    BelowFloor { field: &'static str, floor: i64 },
}

pub fn parse_patch(group: SettingsGroup, body: &Value) -> Result<Vec<Change>, PatchError> {
    let Value::Object(members) = body else {
        return Err(PatchError::BodyNotObject);
    };
    let fields = group.fields();
    if members
        .keys()
        .any(|name| !fields.iter().any(|field| field.api == name))
    {
        return Err(PatchError::Unknown);
    }
    let mut changes = Vec::with_capacity(members.len());
    for field in fields {
        if let Some(value) = members.get(field.api) {
            changes.push(Change {
                field,
                requested: validate(field, value)?,
            });
        }
    }
    Ok(changes)
}

fn validate(field: &'static Field, value: &Value) -> Result<Stored, PatchError> {
    let invalid = PatchError::Invalid { field: field.api };
    match field.kind {
        Kind::Name => {
            let text = value.as_str().ok_or(invalid)?;
            display_text(text).map(Stored::Text).ok_or(invalid)
        }
        Kind::Description => {
            let trimmed = value.as_str().ok_or(invalid)?.trim();
            let acceptable = trimmed.chars().count() <= MAX_DESCRIPTION_CHARS
                && !trimmed.chars().any(char::is_control);
            acceptable
                .then(|| Stored::Text(trimmed.to_owned()))
                .ok_or(invalid)
        }
        Kind::Locale => {
            let code = value
                .as_str()
                .and_then(|text| text.parse::<LocaleCode>().ok())
                .ok_or(invalid)?;
            Ok(Stored::Text(code.as_str().to_owned()))
        }
        Kind::Flag | Kind::InvertedFlag => value.as_bool().map(Stored::Flag).ok_or(invalid),
        Kind::Integer(bounds) => bounded(field, value, bounds),
        Kind::OptionalInteger(bounds) => {
            if value.is_null() {
                Ok(Stored::Null)
            } else {
                bounded(field, value, bounds)
            }
        }
        Kind::SmtpHost => nullable_text(value, smtp::host, invalid),
        Kind::SmtpUsername => nullable_text(value, smtp::username, invalid),
        Kind::SmtpFromName => nullable_text(value, smtp::sender_name, invalid),
        Kind::SmtpFromEmail => nullable_text(value, smtp::sender_email, invalid),
        Kind::SmtpPort => value
            .as_i64()
            .and_then(smtp::port)
            .map(|port| Stored::Integer(i64::from(port)))
            .ok_or(invalid),
        Kind::SmtpSecurity => value
            .as_str()
            .and_then(SmtpSecurity::parse)
            .map(|security| Stored::Text(security.as_str().to_owned()))
            .ok_or(invalid),
        Kind::Secret(_) => match value {
            Value::Null => Ok(Stored::Null),
            Value::String(text) => smtp::password(text)
                .map(|text| Stored::Secret(Secret::new(text.to_owned())))
                .ok_or(invalid),
            _ => Err(invalid),
        },
        Kind::PublicUrl => clearable_text(value, normalize_public_url, invalid),
        Kind::SeoTitle => clearable_text(value, seo::title, invalid),
        Kind::VerificationCode => clearable_text(value, seo::verification_code, invalid),
        Kind::AnalyticsId => clearable_text(value, seo::analytics_id, invalid),
        Kind::CaptchaSiteKey => clearable_text(value, captcha::site_key, invalid),
        Kind::CaptchaProvider => value
            .as_str()
            .and_then(CaptchaChoice::parse)
            .map(|choice| Stored::Text(choice.as_str().to_owned()))
            .ok_or(invalid),
        Kind::Hostnames => hostnames(field, value),
        Kind::Networks => networks(field, value),
    }
}

fn networks(field: &'static Field, value: &Value) -> Result<Stored, PatchError> {
    let invalid = PatchError::Invalid { field: field.api };
    let entries = value.as_array().ok_or(invalid)?;
    let mut networks: Vec<String> = Vec::with_capacity(entries.len());
    for entry in entries {
        let network = entry
            .as_str()
            .and_then(normalize_allowed_network)
            .ok_or(invalid)?
            .to_string();
        if !networks.contains(&network) {
            networks.push(network);
        }
    }
    if networks.len() > MAX_ALLOWED_IPS {
        return Err(PatchError::AboveCeiling {
            field: field.api,
            ceiling: MAX_ALLOWED_IPS as i64,
        });
    }
    Ok(Stored::List(networks))
}

fn hostnames(field: &'static Field, value: &Value) -> Result<Stored, PatchError> {
    let invalid = PatchError::Invalid { field: field.api };
    let entries = value.as_array().ok_or(invalid)?;
    if entries.len() > MAX_LAN_HOSTNAMES {
        return Err(PatchError::AboveCeiling {
            field: field.api,
            ceiling: MAX_LAN_HOSTNAMES as i64,
        });
    }
    let mut names: Vec<String> = Vec::with_capacity(entries.len());
    for entry in entries {
        let name = entry
            .as_str()
            .and_then(normalize_lan_hostname)
            .ok_or(invalid)?;
        if !names.contains(&name) {
            names.push(name);
        }
    }
    Ok(Stored::List(names))
}

/// Like `nullable_text`, and the empty string clears the value too.
fn clearable_text(
    value: &Value,
    accept: impl FnOnce(&str) -> Option<String>,
    invalid: PatchError,
) -> Result<Stored, PatchError> {
    if value.as_str().is_some_and(str::is_empty) {
        return Ok(Stored::Null);
    }
    nullable_text(value, accept, invalid)
}

fn nullable_text(
    value: &Value,
    accept: impl FnOnce(&str) -> Option<String>,
    invalid: PatchError,
) -> Result<Stored, PatchError> {
    match value {
        Value::Null => Ok(Stored::Null),
        Value::String(text) => accept(text).map(Stored::Text).ok_or(invalid),
        _ => Err(invalid),
    }
}

fn bounded(field: &'static Field, value: &Value, bounds: Bounds) -> Result<Stored, PatchError> {
    let number = value
        .as_i64()
        .ok_or(PatchError::Invalid { field: field.api })?;
    if number < bounds.floor {
        return Err(PatchError::BelowFloor {
            field: field.api,
            floor: bounds.floor,
        });
    }
    if number > bounds.ceiling {
        return Err(PatchError::AboveCeiling {
            field: field.api,
            ceiling: bounds.ceiling,
        });
    }
    Ok(Stored::Integer(number))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::features::settings::model::{
        apply_value, spec, Group, ValueType, SETTINGS_REGISTRY,
    };

    fn registry_group(group: SettingsGroup) -> Group {
        match group {
            SettingsGroup::General => Group::General,
            SettingsGroup::Security | SettingsGroup::Captcha => Group::Security,
            SettingsGroup::Quotas => Group::Quotas,
            SettingsGroup::PublicLinks => Group::PublicLinks,
            SettingsGroup::Smtp => Group::Smtp,
            SettingsGroup::Network | SettingsGroup::Seo => Group::General,
        }
    }

    fn expected_type(kind: Kind) -> ValueType {
        match kind {
            Kind::Name
            | Kind::Description
            | Kind::Locale
            | Kind::SmtpHost
            | Kind::SmtpSecurity
            | Kind::SmtpUsername
            | Kind::SmtpFromName
            | Kind::SmtpFromEmail
            | Kind::SeoTitle
            | Kind::VerificationCode
            | Kind::AnalyticsId
            | Kind::CaptchaProvider
            | Kind::CaptchaSiteKey
            | Kind::PublicUrl => ValueType::String,
            Kind::Hostnames | Kind::Networks => ValueType::Json,
            Kind::Flag | Kind::InvertedFlag => ValueType::Boolean,
            Kind::Integer(_) | Kind::OptionalInteger(_) | Kind::SmtpPort => ValueType::Integer,
            Kind::Secret(_) => ValueType::Secret,
        }
    }

    #[test]
    fn unit_group_fields_match_the_settings_registry() {
        for group in SettingsGroup::ALL {
            for field in group.fields() {
                let setting = spec(field.key).unwrap_or_else(|| panic!("{}", field.key));
                assert_eq!(setting.group, registry_group(group), "{}", field.key);
                assert_eq!(
                    setting.value_type,
                    expected_type(field.kind),
                    "{}",
                    field.key
                );
                assert_eq!(
                    setting.slot.is_nullable(),
                    matches!(
                        field.kind,
                        Kind::OptionalInteger(_)
                            | Kind::SmtpHost
                            | Kind::SmtpUsername
                            | Kind::SmtpFromName
                            | Kind::SmtpFromEmail
                            | Kind::SeoTitle
                            | Kind::VerificationCode
                            | Kind::AnalyticsId
                            | Kind::CaptchaSiteKey
                            | Kind::PublicUrl
                    ),
                    "{}",
                    field.key
                );
            }
            // A registry group may be exposed through more than one API group:
            // `network` stores its members in the `general` registry group.
            let exposed: Vec<&str> = SettingsGroup::ALL
                .iter()
                .filter(|other| registry_group(**other) == registry_group(group))
                .flat_map(|other| other.fields().iter().map(|field| field.key))
                .collect();
            for setting in SETTINGS_REGISTRY {
                let dedicated = matches!(
                    setting.key,
                    "setup_completed"
                        | security::PASSWORD_LOGIN_ENABLED_KEY
                        | captcha::VERIFIED_KEY
                );
                if setting.group == registry_group(group) && !dedicated {
                    assert!(
                        exposed.contains(&setting.key),
                        "{} is not exposed",
                        setting.key
                    );
                }
            }
        }
    }

    #[test]
    fn unit_group_views_expose_exactly_the_field_names() {
        let defaults = AppSettings::defaults();
        for group in SettingsGroup::ALL {
            let view = group.view(&defaults);
            let mut names: Vec<&str> = view.keys().map(String::as_str).collect();
            let mut declared: Vec<&str> = group
                .fields()
                .iter()
                .map(|field| field.view_name())
                .collect();
            names.sort_unstable();
            declared.sort_unstable();
            assert_eq!(names, declared, "{}", group.path_name());
            for field in group.fields() {
                if matches!(field.kind, Kind::Secret(_)) {
                    assert_eq!(view[field.view_name()], Value::Bool(false));
                    continue;
                }
                let default = &view[field.view_name()];
                let unset_optional = default.is_null()
                    && matches!(
                        field.kind,
                        Kind::SmtpHost
                            | Kind::SmtpUsername
                            | Kind::SmtpFromName
                            | Kind::SmtpFromEmail
                            | Kind::SeoTitle
                            | Kind::VerificationCode
                            | Kind::AnalyticsId
                            | Kind::CaptchaSiteKey
                            | Kind::PublicUrl
                    );
                assert!(
                    unset_optional || validate(field, default).is_ok(),
                    "the default of {} violates its own rule",
                    field.api
                );
            }
        }
    }

    #[test]
    fn unit_no_group_field_names_an_operator_value() {
        for group in SettingsGroup::ALL {
            for field in group.fields() {
                for variable in crate::config::Variable::ALL {
                    let operator = variable.name().to_ascii_lowercase();
                    assert_ne!(field.key, operator);
                    assert!(!field.api.to_ascii_lowercase().contains("palmyra"));
                }
                for forbidden in [
                    "port", "bind", "proxy", "s3", "endpoint", "bucket", "base_url",
                ] {
                    let smtp_port = forbidden == "port" && field.key == "smtp_port";
                    assert!(smtp_port || !field.key.contains(forbidden), "{}", field.key);
                }
            }
        }
    }

    #[test]
    fn unit_every_accepted_boundary_value_survives_the_startup_decoder() {
        for group in SettingsGroup::ALL {
            for field in group.fields() {
                let mut candidates: Vec<Value> = Vec::new();
                match field.kind {
                    Kind::Integer(bounds) => {
                        candidates.extend([bounds.floor, bounds.ceiling].map(Value::from));
                    }
                    Kind::OptionalInteger(bounds) => {
                        candidates.extend([bounds.floor, bounds.ceiling].map(Value::from));
                        candidates.push(Value::Null);
                    }
                    Kind::Flag | Kind::InvertedFlag => {
                        candidates.extend([Value::from(true), Value::from(false)]);
                    }
                    Kind::Locale => candidates.extend(
                        LocaleCode::ALL
                            .iter()
                            .map(|code| Value::from(code.as_str())),
                    ),
                    Kind::Name => candidates.push(Value::from("n".repeat(100))),
                    Kind::Description => {
                        candidates.extend([Value::from(""), Value::from("d".repeat(300))]);
                    }
                    Kind::SmtpHost => candidates.extend([
                        Value::from("smtp.example.com"),
                        Value::from("127.0.0.1"),
                        Value::Null,
                    ]),
                    Kind::SmtpPort => candidates.extend([Value::from(1), Value::from(65_535)]),
                    Kind::SmtpSecurity => {
                        candidates.extend(["starttls", "implicit", "none"].map(Value::from));
                    }
                    Kind::SmtpUsername => candidates.extend([
                        Value::from("mailer"),
                        Value::from("u".repeat(255)),
                        Value::Null,
                    ]),
                    Kind::SmtpFromName => {
                        candidates.extend([Value::from("Palmyra"), Value::Null]);
                    }
                    Kind::SmtpFromEmail => {
                        candidates.extend([Value::from("palmyra@example.com"), Value::Null]);
                    }
                    Kind::PublicUrl => candidates.extend([
                        Value::from("https://files.example.com"),
                        Value::from("https://[2001:db8::1]:8443"),
                        Value::from("http://localhost:5487"),
                        Value::Null,
                    ]),
                    Kind::Hostnames => candidates.extend([
                        Value::from(Vec::<String>::new()),
                        Value::from(
                            (0..MAX_LAN_HOSTNAMES)
                                .map(|index| format!("host-{index}.lan"))
                                .collect::<Vec<_>>(),
                        ),
                    ]),
                    Kind::Networks => candidates.extend([
                        Value::from(Vec::<String>::new()),
                        Value::from(vec!["192.168.1.0/24", "100.100.53.0/24", "fd00::/8"]),
                        Value::from(vec!["0.0.0.0/0", "::/0"]),
                    ]),
                    Kind::SeoTitle => {
                        candidates.extend([Value::from("n".repeat(100)), Value::Null]);
                    }
                    Kind::VerificationCode => {
                        candidates.extend([Value::from("aZ0-_".repeat(20)), Value::Null]);
                    }
                    Kind::AnalyticsId => {
                        candidates.extend([Value::from("G-AB12CD34EF"), Value::Null]);
                    }
                    Kind::CaptchaProvider => {
                        candidates.extend(["off", "turnstile", "recaptcha"].map(Value::from));
                    }
                    Kind::CaptchaSiteKey => {
                        candidates.extend([Value::from("aZ0-_".repeat(20)), Value::Null]);
                    }
                    Kind::Secret(_) => {}
                }
                for candidate in candidates {
                    let stored = validate(field, &candidate).unwrap();
                    let change = Change {
                        field,
                        requested: stored,
                    };
                    let mut settings = AppSettings::defaults();
                    apply_value(
                        &mut settings,
                        spec(field.key).unwrap(),
                        &change.stored().json(),
                    )
                    .unwrap_or_else(|_| panic!("{} = {candidate}", field.api));
                    let view = group.view(&settings);
                    assert_eq!(view[field.view_name()], candidate, "{}", field.api);
                }
            }
        }
    }

    #[test]
    fn unit_patch_parsing_distinguishes_absent_null_and_invalid() {
        let quotas = SettingsGroup::Quotas;
        assert_eq!(parse_patch(quotas, &json!({})).unwrap(), vec![]);
        let only_one = parse_patch(quotas, &json!({ "maxFileSizeBytes": 7 })).unwrap();
        assert_eq!(only_one.len(), 1);
        assert_eq!(only_one[0].field.api, "maxFileSizeBytes");
        let nulled = parse_patch(quotas, &json!({ "defaultUserQuotaBytes": null })).unwrap();
        assert_eq!(nulled[0].requested, Stored::Null);
        assert_eq!(
            parse_patch(SettingsGroup::General, &json!({ "appName": null })),
            Err(PatchError::Invalid { field: "appName" })
        );
        assert_eq!(
            parse_patch(SettingsGroup::Security, &json!({ "passwordMinLength": 7 })),
            Err(PatchError::BelowFloor {
                field: "passwordMinLength",
                floor: 8
            })
        );
        assert_eq!(
            parse_patch(SettingsGroup::Security, &json!({ "recentAuthMinutes": 16 })),
            Err(PatchError::AboveCeiling {
                field: "recentAuthMinutes",
                ceiling: 15
            })
        );
        assert_eq!(
            parse_patch(
                SettingsGroup::Security,
                &json!({ "nope": 1, "passwordMinLength": 7 })
            ),
            Err(PatchError::Unknown)
        );
        assert_eq!(
            parse_patch(SettingsGroup::General, &json!([1])),
            Err(PatchError::BodyNotObject)
        );
    }

    #[test]
    fn unit_hide_version_is_stored_inverted() {
        let changes = parse_patch(SettingsGroup::General, &json!({ "hideVersion": true })).unwrap();
        assert_eq!(changes[0].field.key, "show_version");
        assert_eq!(changes[0].requested, Stored::Flag(true));
        assert_eq!(changes[0].stored(), Stored::Flag(false));
    }

    #[test]
    fn unit_network_patch_normalizes_and_bounds_its_members() {
        let network = SettingsGroup::Network;
        let changes = parse_patch(
            network,
            &json!({
                "publicUrl": "HTTPS://Files.Example.com:443/",
                "lanHostnames": ["Palmyra.LAN", "palmyra.lan.", "nas"],
            }),
        )
        .unwrap();
        assert_eq!(
            changes[0].requested,
            Stored::Text("https://files.example.com".to_owned())
        );
        assert_eq!(
            changes[1].requested,
            Stored::List(vec!["palmyra.lan".to_owned(), "nas".to_owned()])
        );
        assert_eq!(
            parse_patch(network, &json!({ "publicUrl": "" })).unwrap()[0].requested,
            Stored::Null
        );
        for rejected in [
            json!({ "publicUrl": "https://files.example.com/palmyra" }),
            json!({ "publicUrl": "https://files.example.com/?q=1" }),
            json!({ "publicUrl": "http://files.example.com" }),
            json!({ "publicUrl": 7 }),
            json!({ "lanHostnames": ["192.168.1.50"] }),
            json!({ "lanHostnames": "palmyra.lan" }),
            json!({ "lanHostnames": [null] }),
            json!({ "allowedIps": null }),
            json!({ "allowedIps": ["192.168.1.0/33"] }),
            json!({ "allowedIps": ["nas.lan"] }),
        ] {
            assert!(
                matches!(
                    parse_patch(network, &rejected),
                    Err(PatchError::Invalid { .. })
                ),
                "{rejected}"
            );
        }
        let eleven: Vec<String> = (0..=MAX_LAN_HOSTNAMES)
            .map(|index| format!("host-{index}.lan"))
            .collect();
        assert_eq!(
            parse_patch(network, &json!({ "lanHostnames": eleven })),
            Err(PatchError::AboveCeiling {
                field: "lanHostnames",
                ceiling: 10
            })
        );
    }
}
