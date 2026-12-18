use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{Field, Kind};
use crate::features::settings::model::AppSettings;
use crate::features::users::model::display_text;

pub const MAX_VERIFICATION_CHARS: usize = 100;
const ANALYTICS_PREFIX: &str = "G-";
const ANALYTICS_ID_CHARS: std::ops::RangeInclusive<usize> = 4..=20;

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
    Field::new("analyticsId", "seo_analytics_id", Kind::AnalyticsId),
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

/// A Google Analytics measurement ID, `G-` and letters or digits, in capitals.
pub fn analytics_id(text: &str) -> Option<String> {
    let id = text.trim().to_ascii_uppercase();
    let code = id.strip_prefix(ANALYTICS_PREFIX)?;
    let acceptable = ANALYTICS_ID_CHARS.contains(&code.len())
        && code.bytes().all(|byte| byte.is_ascii_alphanumeric());
    acceptable.then_some(id)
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
    /// The Google Analytics measurement ID; visits to the home page are counted
    /// with it, and no other page carries it.
    #[schema(required = true, example = "G-AB12CD34EF", max_length = 22)]
    pub analytics_id: Option<String>,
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
            analytics_id: seo.analytics_id.clone(),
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
    /// `G-` and 4–20 letters or digits; `null` or the empty string removes it.
    #[schema(value_type = Option<String>, nullable = true, max_length = 22)]
    pub analytics_id: Option<Option<String>>,
}

#[cfg(test)]
mod tests {
    use super::{analytics_id, verification_code};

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

    #[test]
    fn unit_analytics_id_is_a_measurement_id() {
        assert_eq!(
            analytics_id(" g-ab12cd34ef ").as_deref(),
            Some("G-AB12CD34EF")
        );
        for refused in [
            "",
            "G-",
            "AB12CD34EF",
            "GTM-AB12CD",
            "UA-12345-1",
            "G-AB12\"/>",
            "<script>",
            "G-ABCDEFGHIJKLMNOPQRSTU",
        ] {
            assert_eq!(analytics_id(refused), None, "{refused}");
        }
    }
}
