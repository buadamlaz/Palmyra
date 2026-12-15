use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{Field, Kind};
use crate::features::settings::model::AppSettings;

pub const FIELDS: &[Field] = &[
    Field::new("appName", "app_name", Kind::Name),
    Field::new("appDescription", "app_description", Kind::Description),
    Field::new("defaultLocale", "default_locale", Kind::Locale),
    Field::new("hideVersion", "show_version", Kind::InvertedFlag),
    Field::new("poweredByVisible", "powered_by_visible", Kind::Flag),
    Field::new("emailLogoVisible", "email_logo_enabled", Kind::Flag),
    Field::new("showHomePage", "home_page_enabled", Kind::Flag),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GeneralSettings {
    #[schema(example = "Palmyra", min_length = 1, max_length = 100)]
    pub app_name: String,
    #[schema(example = "Self-hosted file transfer", max_length = 300)]
    pub app_description: String,
    #[schema(example = "en-US")]
    pub default_locale: String,
    pub hide_version: bool,
    pub powered_by_visible: bool,
    /// Mails carry the site logo inline; off, they show the name only.
    pub email_logo_visible: bool,
    /// `/` shows the public home page; off, visitors land on the sign-in page.
    pub show_home_page: bool,
}

impl From<&AppSettings> for GeneralSettings {
    fn from(settings: &AppSettings) -> Self {
        let general = &settings.general;
        Self {
            app_name: general.app_name.clone(),
            app_description: general.app_description.clone(),
            default_locale: general.default_locale.as_str().to_owned(),
            hide_version: !general.show_version,
            powered_by_visible: general.powered_by_visible,
            email_logo_visible: general.email_logo_enabled,
            show_home_page: general.home_page_enabled,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneralPatch {
    /// Trimmed, 1–100 characters, no control characters.
    #[schema(
        nullable = false,
        example = "Palmyra",
        min_length = 1,
        max_length = 100
    )]
    pub app_name: Option<String>,
    /// Trimmed, at most 300 characters, no control characters. The empty string clears the description.
    #[schema(nullable = false, max_length = 300)]
    pub app_description: Option<String>,
    /// One of the 23 supported locales.
    #[schema(nullable = false, example = "en-US")]
    pub default_locale: Option<String>,
    #[schema(nullable = false)]
    pub hide_version: Option<bool>,
    #[schema(nullable = false)]
    pub powered_by_visible: Option<bool>,
    #[schema(nullable = false)]
    pub email_logo_visible: Option<bool>,
    #[schema(nullable = false)]
    pub show_home_page: Option<bool>,
}
