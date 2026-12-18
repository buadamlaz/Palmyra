//! The public address of the instance, read live.
//!
//! Every link the product hands out is built from [`PublicAddress::effective`]
//! and never from a request's `Host`. The handle reads the settings snapshot
//! on every call, so a saved `public_url` takes effect on the next request
//! without a restart.

use std::sync::Arc;

use arc_swap::ArcSwapOption;
use ipnet::IpNet;
use url::Url;

use super::model::AppSettings;
use super::network::is_public_domain;
use super::snapshot::SettingsHandle;
use crate::config::{PublicBaseUrl, PublicBaseUrlSource};

#[derive(Clone)]
pub struct PublicAddress {
    operator: Arc<PublicBaseUrl>,
    settings: SettingsHandle,
    /// `PALMYRA_ALLOWED_IPS`, which wins over the stored setting.
    allowed_ips: Option<Arc<[IpNet]>>,
    /// The last snapshot and the settings it was built from: every request
    /// classifies its host against it, so it is rebuilt only when the
    /// settings change, not copied per request.
    cache: Arc<ArcSwapOption<CachedSnapshot>>,
}

struct CachedSnapshot {
    source: Arc<AppSettings>,
    snapshot: Arc<AddressSnapshot>,
}

impl std::fmt::Debug for PublicAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PublicAddress")
            .field("operator", &self.operator.url().as_str())
            .finish_non_exhaustive()
    }
}

/// One consistent read of everything that decides a request's access scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressSnapshot {
    /// The operator's `PALMYRA_BASE_URL`, else the `public_url` setting.
    pub configured: Option<Url>,
    /// `configured`, else the defaulted base URL.
    pub effective: Url,
    /// The IP addresses the instance may be opened at; empty allows every one.
    pub allowed_ips: Vec<IpNet>,
    pub lan_hostnames: Vec<String>,
    /// First-run setup is done. Until then every host is served, so setup can
    /// be reached on whatever address the instance was installed with.
    pub setup_completed: bool,
}

impl PublicAddress {
    pub fn new(operator: PublicBaseUrl, settings: SettingsHandle) -> Self {
        Self {
            operator: Arc::new(operator),
            settings,
            allowed_ips: None,
            cache: Arc::new(ArcSwapOption::empty()),
        }
    }

    /// Applies `PALMYRA_ALLOWED_IPS`: when set it decides the allowed addresses.
    #[must_use]
    pub fn with_allowed_ips(mut self, allowed_ips: Option<Vec<IpNet>>) -> Self {
        self.allowed_ips = allowed_ips.map(Arc::from);
        // A snapshot built without the override must not be reused.
        self.cache = Arc::new(ArcSwapOption::empty());
        self
    }

    pub const fn allowed_ips_locked(&self) -> bool {
        self.allowed_ips.is_some()
    }

    /// An address that never changes: the operator base URL over the
    /// documented setting defaults. For callers without a settings service.
    pub fn fixed(operator: PublicBaseUrl) -> Self {
        Self::new(operator, SettingsHandle::documented_defaults())
    }

    /// [`Self::fixed`] for an instance whose first-run setup is done, so
    /// unknown hosts are refused instead of served as local addresses.
    #[cfg(test)]
    pub fn fixed_after_setup(operator: PublicBaseUrl) -> Self {
        let mut settings = crate::features::settings::model::AppSettings::defaults();
        settings.general.setup_completed = true;
        Self::new(operator, SettingsHandle::new(settings))
    }

    pub fn operator(&self) -> &PublicBaseUrl {
        &self.operator
    }

    /// `PALMYRA_BASE_URL` is set, so the setting is shown read-only and ignored.
    pub fn locked(&self) -> bool {
        self.operator.source() == PublicBaseUrlSource::Configured
    }

    pub fn configured(&self) -> Option<Url> {
        configured(&self.operator, &self.settings.load())
    }

    /// The base URL links are built from.
    pub fn effective(&self) -> Url {
        self.configured()
            .unwrap_or_else(|| self.operator.url().clone())
    }

    /// The public address, when it names a public domain.
    pub fn public_domain(&self) -> Option<Url> {
        self.configured()
            .filter(|url| url.host().is_some_and(|host| is_public_domain(&host)))
    }

    /// The address as it stands, shared until the settings change.
    pub fn snapshot(&self) -> Arc<AddressSnapshot> {
        let settings = self.settings.load();
        if let Some(cached) = self.cache.load().as_ref() {
            if Arc::ptr_eq(&cached.source, &settings) {
                return Arc::clone(&cached.snapshot);
            }
        }
        let snapshot = Arc::new(self.build(&settings));
        self.cache.store(Some(Arc::new(CachedSnapshot {
            source: settings,
            snapshot: Arc::clone(&snapshot),
        })));
        snapshot
    }

    fn build(&self, settings: &AppSettings) -> AddressSnapshot {
        let configured = configured(&self.operator, settings);
        AddressSnapshot {
            effective: configured
                .clone()
                .unwrap_or_else(|| self.operator.url().clone()),
            configured,
            allowed_ips: match &self.allowed_ips {
                Some(networks) => networks.to_vec(),
                // The settings decoder accepts normalised networks only.
                None => settings
                    .general
                    .allowed_ips
                    .iter()
                    .filter_map(|text| text.parse::<IpNet>().ok())
                    .collect(),
            },
            lan_hostnames: settings.general.lan_hostnames.clone(),
            setup_completed: settings.setup_completed(),
        }
    }
}

impl From<PublicBaseUrl> for PublicAddress {
    fn from(operator: PublicBaseUrl) -> Self {
        Self::fixed(operator)
    }
}

impl From<&PublicBaseUrl> for PublicAddress {
    fn from(operator: &PublicBaseUrl) -> Self {
        Self::fixed(operator.clone())
    }
}

fn configured(operator: &PublicBaseUrl, settings: &AppSettings) -> Option<Url> {
    match operator.source() {
        PublicBaseUrlSource::Configured => Some(operator.url().clone()),
        PublicBaseUrlSource::Defaulted => settings.general.public_url.clone(),
    }
}

/// A base URL as the API shows it: no trailing slash.
pub fn display(url: &Url) -> String {
    url.as_str().trim_end_matches('/').to_owned()
}

#[cfg(test)]
mod tests {
    use ipnet::IpNet;
    use url::Url;

    use super::{display, PublicAddress};
    use crate::config::{EnvironmentSource, OperatorConfig};
    use crate::features::settings::model::AppSettings;
    use crate::features::settings::SettingsHandle;

    fn operator(vars: &[(&str, &str)]) -> crate::config::PublicBaseUrl {
        OperatorConfig::load(&EnvironmentSource::from_vars(vars.iter().copied()))
            .unwrap()
            .config
            .base_url
    }

    fn with_public_url(url: Option<&str>) -> SettingsHandle {
        let mut settings = AppSettings::defaults();
        settings.general.public_url = url.map(|text| Url::parse(text).unwrap());
        SettingsHandle::new(settings)
    }

    #[test]
    fn unit_public_address_prefers_operator_then_setting_then_default() {
        let defaulted = PublicAddress::new(operator(&[]), with_public_url(None));
        assert!(!defaulted.locked());
        assert_eq!(defaulted.configured(), None);
        assert_eq!(display(&defaulted.effective()), "http://localhost:5487");

        let set = PublicAddress::new(
            operator(&[]),
            with_public_url(Some("https://files.example.com")),
        );
        assert!(!set.locked());
        assert_eq!(
            set.configured().map(|url| display(&url)).as_deref(),
            Some("https://files.example.com")
        );
        assert_eq!(display(&set.effective()), "https://files.example.com");

        let locked = PublicAddress::new(
            operator(&[("PALMYRA_BASE_URL", "https://env.example.com/palmyra")]),
            with_public_url(Some("https://files.example.com")),
        );
        assert!(locked.locked());
        assert_eq!(
            display(&locked.effective()),
            "https://env.example.com/palmyra"
        );
    }

    #[test]
    fn unit_public_address_reads_the_live_snapshot() {
        let settings = with_public_url(None);
        let address = PublicAddress::new(operator(&[]), settings.clone());
        assert_eq!(address.configured(), None);
        let mut next = AppSettings::defaults();
        next.general.public_url = Some(Url::parse("https://files.example.com").unwrap());
        next.general.allowed_ips = vec!["192.168.1.0/24".to_owned()];
        settings.replace_for_test(next);
        let snapshot = address.snapshot();
        assert_eq!(
            snapshot.configured.as_ref().map(display).as_deref(),
            Some("https://files.example.com")
        );
        assert_eq!(
            snapshot.allowed_ips,
            ["192.168.1.0/24".parse::<IpNet>().unwrap()]
        );
    }

    #[test]
    fn snapshot_is_shared_until_the_settings_change() {
        let handle = SettingsHandle::new(AppSettings::defaults());
        let address = PublicAddress::new(operator(&[]), handle.clone());
        let first = address.snapshot();
        assert!(std::sync::Arc::ptr_eq(&first, &address.snapshot()));
        assert!(std::sync::Arc::ptr_eq(&first, &address.clone().snapshot()));

        let mut changed = AppSettings::defaults();
        changed.general.lan_hostnames = vec!["nas.home".to_owned()];
        handle.replace_for_test(changed);
        let second = address.snapshot();
        assert!(!std::sync::Arc::ptr_eq(&first, &second));
        assert_eq!(second.lan_hostnames, ["nas.home"]);
    }

    #[test]
    fn allowed_ips_override_is_not_served_from_an_earlier_snapshot() {
        let address =
            PublicAddress::new(operator(&[]), SettingsHandle::new(AppSettings::defaults()));
        assert!(address.snapshot().allowed_ips.is_empty());
        let tailnet: IpNet = "100.100.53.0/24".parse().unwrap();
        let forced = address.with_allowed_ips(Some(vec![tailnet]));
        assert!(forced.allowed_ips_locked());
        assert_eq!(forced.snapshot().allowed_ips, [tailnet]);
    }
}
