use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{Bounds, Field, Kind, MAX_SAFE_BYTES};
use crate::domain::bytes::ByteSize;
use crate::features::settings::model::AppSettings;

pub const LIFETIME_DAYS: Bounds = Bounds::unbounded_above(1);
pub const TOTAL_BYTES: Bounds = Bounds::new(1, MAX_SAFE_BYTES);
pub const LINK_MAIL_HOURLY: Bounds = Bounds::new(1, 100_000);

pub const FIELDS: &[Field] = &[
    Field::new(
        "maxPublicLinkLifetimeDays",
        "max_public_link_lifetime_days",
        Kind::OptionalInteger(LIFETIME_DAYS),
    ),
    Field::new(
        "reverseShareDefaultMaxTotalBytes",
        "reverse_share_default_max_total_bytes",
        Kind::OptionalInteger(TOTAL_BYTES),
    ),
    Field::new("linkMailEnabled", "link_mail_enabled", Kind::Flag),
    Field::new(
        "linkMailInstanceHourlyLimit",
        "link_mail_instance_hourly_limit",
        Kind::Integer(LINK_MAIL_HOURLY),
    ),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicLinkSettings {
    /// `null` means no maximum.
    #[schema(required = true, minimum = 1)]
    pub max_public_link_lifetime_days: Option<u32>,
    /// The total size a new upload link starts with; owners may change or
    /// clear it per link. `null` means unlimited.
    #[schema(required = true, minimum = 1, maximum = 9_007_199_254_740_991_u64)]
    pub reverse_share_default_max_total_bytes: Option<u64>,
    /// Users may send their share links and receive-link invites by e-mail.
    /// When off, those requests answer `LINK_MAIL_DISABLED`.
    pub link_mail_enabled: bool,
    /// Link mails (share recipients and receive-link invites) the whole
    /// instance queues per rolling hour; past it a request answers
    /// `RATE_LIMITED` with scope `link_mail.instance_hourly`.
    #[schema(minimum = 1, maximum = 100_000)]
    pub link_mail_instance_hourly_limit: u32,
}

impl From<&AppSettings> for PublicLinkSettings {
    fn from(settings: &AppSettings) -> Self {
        Self {
            max_public_link_lifetime_days: settings.public_links.max_public_link_lifetime_days,
            reverse_share_default_max_total_bytes: settings
                .public_links
                .reverse_share_default_max_total_bytes
                .map(ByteSize::get),
            link_mail_enabled: settings.public_links.link_mail_enabled,
            link_mail_instance_hourly_limit: settings.public_links.link_mail_instance_hourly_limit,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublicLinkPatch {
    /// Absent leaves the value unchanged; explicit `null` removes the maximum.
    #[schema(value_type = Option<u32>, nullable = true, minimum = 1)]
    pub max_public_link_lifetime_days: Option<Option<u32>>,
    /// Absent leaves the value unchanged; explicit `null` stores unlimited.
    #[schema(value_type = Option<u64>, nullable = true, minimum = 1, maximum = 9_007_199_254_740_991_u64)]
    pub reverse_share_default_max_total_bytes: Option<Option<u64>>,
    #[schema(nullable = false)]
    pub link_mail_enabled: Option<bool>,
    #[schema(nullable = false, minimum = 1, maximum = 100_000)]
    pub link_mail_instance_hourly_limit: Option<u32>,
}
