use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{Field, Kind};
use crate::features::settings::model::AppSettings;
use crate::features::users::model::display_text;

pub const MAX_VERIFICATION_CHARS: usize = 100;

pub const FIELDS: &[Field] = &[
    Field::new("title", "seo_title", Kind::SeoTitle),
    Field::new("description", "app_description", Kind::Description),
    Field::new("homeIndex", "seo_home_index", Kind::Flag),
    Field::new("homeFollow", "seo_home_follow", Kind::Flag),
    Field::new("shareIndex", "seo_share_index", Kind::Flag),
    Field::new("shareFollow", "seo_share_follow", Kind::Flag),
    Field::new(
        "verificationCode",
        "seo_verification_code",
        Kind::VerificationCode,
    ),
];

/// The page title under the server-name rules.
pub fn title(text: &str) -> Option<String> {
    display_text(text)
}

/// The code Google gives for the HTML tag method, without the tag around it.
pub fn verification_code(text: &str) -> Option<String> {
    let code = text.trim();
    let acceptable = (1..=MAX_VERIFICATION_CHARS).contains(&code.len())
        && code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    acceptable.then(|| code.to_owned())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SeoSettings {
    /// The title of the public pages; `null` uses the server name.
    #[schema(required = true, max_length = 100)]
    pub title: Option<String>,
    /// The site description search results and link cards show.
    #[schema(example = "Self-hosted file transfer", max_length = 300)]
    pub description: String,
    /// Search engines may list the home page.
    pub home_index: bool,
    /// Search engines may follow the links on the home page.
    pub home_follow: bool,
    /// Search engines may list open shares without a password. Every other
    /// page, and the content of shared files, is always closed to them.
    pub share_index: bool,
    /// Search engines may follow the links on those share pages.
    pub share_follow: bool,
    /// The Google site verification code the home page carries.
    #[schema(required = true, max_length = 100)]
    pub verification_code: Option<String>,
}

impl From<&AppSettings> for SeoSettings {
    fn from(settings: &AppSettings) -> Self {
        let seo = &settings.seo;
        Self {
            title: seo.title.clone(),
            description: settings.general.app_description.clone(),
            home_index: seo.home_index,
            home_follow: seo.home_follow,
            share_index: seo.share_index,
            share_follow: seo.share_follow,
            verification_code: seo.verification_code.clone(),
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SeoPatch {
    /// Trimmed, 1–100 characters, no control characters; `null` or the empty
    /// string returns to the server name.
    #[schema(value_type = Option<String>, nullable = true, max_length = 100)]
    pub title: Option<Option<String>>,
    /// Trimmed, at most 300 characters, no control characters. The empty string clears the description.
    #[schema(nullable = false, max_length = 300)]
    pub description: Option<String>,
    #[schema(nullable = false)]
    pub home_index: Option<bool>,
    #[schema(nullable = false)]
    pub home_follow: Option<bool>,
    #[schema(nullable = false)]
    pub share_index: Option<bool>,
    #[schema(nullable = false)]
    pub share_follow: Option<bool>,
    /// Letters, digits, `-` and `_`, at most 100; `null` or the empty string removes it.
    #[schema(value_type = Option<String>, nullable = true, max_length = 100)]
    pub verification_code: Option<Option<String>>,
}

#[cfg(test)]
mod tests {
    use super::verification_code;

    #[test]
    fn unit_verification_code_is_the_bare_code() {
        assert_eq!(
            verification_code("  AbC-12_x ").as_deref(),
            Some("AbC-12_x")
        );
        for refused in ["", "a b", "<meta name=\"x\">", &"a".repeat(101)] {
            assert_eq!(verification_code(refused), None, "{refused}");
        }
    }
}
