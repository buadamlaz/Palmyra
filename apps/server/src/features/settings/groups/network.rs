use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{Field, Kind};
use crate::features::settings::address::display;
use crate::features::settings::model::AppSettings;

pub const PUBLIC_URL_KEY: &str = "public_url";
pub const ALLOWED_IPS_KEY: &str = "allowed_ips";
pub const LAN_HOSTNAMES_KEY: &str = "lan_hostnames";

pub const FIELDS: &[Field] = &[
    Field::new("publicUrl", PUBLIC_URL_KEY, Kind::PublicUrl),
    Field::new("allowedIps", ALLOWED_IPS_KEY, Kind::Networks),
    Field::new("lanHostnames", LAN_HOSTNAMES_KEY, Kind::Hostnames),
];

/// The stored members of the `network` group, as the patch compares them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkValues {
    pub public_url: Option<String>,
    pub allowed_ips: Vec<String>,
    pub lan_hostnames: Vec<String>,
}

impl From<&AppSettings> for NetworkValues {
    fn from(settings: &AppSettings) -> Self {
        let general = &settings.general;
        Self {
            public_url: general.public_url.as_ref().map(display),
            allowed_ips: general.allowed_ips.clone(),
            lan_hostnames: general.lan_hostnames.clone(),
        }
    }
}

/// How the instance is reached: the public address links are built from,
/// the IP addresses it may be opened at and the extra local names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NetworkSettings {
    /// The stored public address, an origin such as `https://files.example.com`;
    /// `null` when unset. Ignored while `publicUrlLocked` is `true`.
    #[schema(required = true, example = "https://files.example.com")]
    pub public_url: Option<String>,
    /// The IP addresses the instance may be opened at, as CIDR ranges such as
    /// `192.168.1.0/24`; empty allows every address. Names other than the
    /// public host and `lanHostnames` are refused whatever this says, and
    /// `localhost` and loopback addresses always work. While
    /// `allowedIpsLocked` is `true` this reports `PALMYRA_ALLOWED_IPS`.
    #[schema(max_items = 32, example = json!(["192.168.1.0/24", "100.100.53.0/24"]))]
    pub allowed_ips: Vec<String>,
    /// Extra local host names such as `palmyra.lan` or a Tailscale name,
    /// lower-case, at most 10.
    #[schema(max_items = 10, example = json!(["palmyra.lan"]))]
    pub lan_hostnames: Vec<String>,
    /// `PALMYRA_BASE_URL` is set: it decides the public address and
    /// `publicUrl` cannot be changed here.
    pub public_url_locked: bool,
    /// `PALMYRA_ALLOWED_IPS` is set: it decides the allowed addresses, which
    /// `allowedIps` then reports, and a stored change has no effect.
    pub allowed_ips_locked: bool,
    /// The base URL every link is built from right now: `PALMYRA_BASE_URL`,
    /// else `publicUrl`, else the local default.
    #[schema(example = "https://files.example.com")]
    pub effective_public_url: String,
    /// `PALMYRA_TRUST_PROXY` names at least one proxy. Behind a tunnel or
    /// reverse proxy it should name that proxy's address only.
    pub trust_proxy_configured: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NetworkPatch {
    /// An origin only: `https://host[:port]` without path, query, fragment or
    /// user information; `http` only for `localhost` and loopback addresses.
    /// Normalised (lower-case host, default port removed). `null` or `""`
    /// clears it. Refused with `PUBLIC_URL_LOCKED` while `PALMYRA_BASE_URL` is set.
    #[schema(example = "https://files.example.com")]
    pub public_url: Option<String>,
    /// At most 32 IP addresses or CIDR ranges, stored as normalised networks
    /// without duplicates (`192.168.1.1/24` becomes `192.168.1.0/24`). An empty
    /// list allows every address.
    #[schema(nullable = false, max_items = 32)]
    pub allowed_ips: Option<Vec<String>>,
    /// At most 10 DNS names, not IP literals and not the public host. Stored
    /// lower-case without duplicates.
    #[schema(nullable = false, max_items = 10)]
    pub lan_hostnames: Option<Vec<String>>,
}
