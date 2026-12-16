use std::collections::BTreeMap;
use std::ffi::OsString;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use figment::value::{Dict, Map, Value};
use figment::{Figment, Metadata, Profile, Provider};
use ipnet::IpNet;
use url::Url;

use super::validate::{self, ConfigError};
use crate::domain::secret::Secret;
pub use crate::infra::telemetry::LogFormat;

pub const STARTUP_BASE_URL_DEFAULTED: &str = "STARTUP_BASE_URL_DEFAULTED";

const VARIABLE_PREFIX: &str = "PALMYRA_";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Variable {
    Host,
    Port,
    BaseUrl,
    DataDir,
    FilesDir,
    TrustProxy,
    AllowedIps,
    SetupCode,
    LogLevel,
    LogFormat,
    StorageProvider,
    S3Profile,
    S3Endpoint,
    S3PublicEndpoint,
    S3Region,
    S3Bucket,
    S3AccessKey,
    S3SecretKey,
    S3ForcePathStyle,
    S3CaFile,
    S3RejectUnauthorized,
    S3MultipartTtlHours,
    S3RequirePartChecksums,
    DbReadConnections,
    DbSynchronous,
    ZipMaxEntries,
    JobWorkers,
    ShutdownGraceSecs,
    UploadBufferBytes,
    MaxConcurrentTransfers,
    StorageOrphanReap,
    DefaultLanguage,
}

impl Variable {
    pub const ALL: [Self; 32] = [
        Self::Host,
        Self::Port,
        Self::BaseUrl,
        Self::DataDir,
        Self::FilesDir,
        Self::TrustProxy,
        Self::AllowedIps,
        Self::SetupCode,
        Self::LogLevel,
        Self::LogFormat,
        Self::StorageProvider,
        Self::S3Profile,
        Self::S3Endpoint,
        Self::S3PublicEndpoint,
        Self::S3Region,
        Self::S3Bucket,
        Self::S3AccessKey,
        Self::S3SecretKey,
        Self::S3ForcePathStyle,
        Self::S3CaFile,
        Self::S3RejectUnauthorized,
        Self::S3MultipartTtlHours,
        Self::S3RequirePartChecksums,
        Self::DbReadConnections,
        Self::DbSynchronous,
        Self::ZipMaxEntries,
        Self::JobWorkers,
        Self::ShutdownGraceSecs,
        Self::UploadBufferBytes,
        Self::MaxConcurrentTransfers,
        Self::StorageOrphanReap,
        Self::DefaultLanguage,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Host => "PALMYRA_HOST",
            Self::Port => "PALMYRA_PORT",
            Self::BaseUrl => "PALMYRA_BASE_URL",
            Self::DataDir => "PALMYRA_DATA_DIR",
            Self::FilesDir => "PALMYRA_FILES_DIR",
            Self::TrustProxy => "PALMYRA_TRUST_PROXY",
            Self::AllowedIps => "PALMYRA_ALLOWED_IPS",
            Self::SetupCode => "PALMYRA_SETUP_CODE",
            Self::LogLevel => "PALMYRA_LOG_LEVEL",
            Self::LogFormat => "PALMYRA_LOG_FORMAT",
            Self::StorageProvider => "PALMYRA_STORAGE_PROVIDER",
            Self::S3Profile => "PALMYRA_S3_PROFILE",
            Self::S3Endpoint => "PALMYRA_S3_ENDPOINT",
            Self::S3PublicEndpoint => "PALMYRA_S3_PUBLIC_ENDPOINT",
            Self::S3Region => "PALMYRA_S3_REGION",
            Self::S3Bucket => "PALMYRA_S3_BUCKET",
            Self::S3AccessKey => "PALMYRA_S3_ACCESS_KEY",
            Self::S3SecretKey => "PALMYRA_S3_SECRET_KEY",
            Self::S3ForcePathStyle => "PALMYRA_S3_FORCE_PATH_STYLE",
            Self::S3CaFile => "PALMYRA_S3_CA_FILE",
            Self::S3RejectUnauthorized => "PALMYRA_S3_REJECT_UNAUTHORIZED",
            Self::S3MultipartTtlHours => "PALMYRA_S3_MULTIPART_TTL_HOURS",
            Self::S3RequirePartChecksums => "PALMYRA_S3_REQUIRE_PART_CHECKSUMS",
            Self::DbReadConnections => "PALMYRA_DB_READ_CONNECTIONS",
            Self::DbSynchronous => "PALMYRA_DB_SYNCHRONOUS",
            Self::ZipMaxEntries => "PALMYRA_ZIP_MAX_ENTRIES",
            Self::JobWorkers => "PALMYRA_JOB_WORKERS",
            Self::ShutdownGraceSecs => "PALMYRA_SHUTDOWN_GRACE_SECS",
            Self::UploadBufferBytes => "PALMYRA_UPLOAD_BUFFER_BYTES",
            Self::MaxConcurrentTransfers => "PALMYRA_MAX_CONCURRENT_TRANSFERS",
            Self::StorageOrphanReap => "PALMYRA_STORAGE_ORPHAN_REAP",
            Self::DefaultLanguage => "PALMYRA_DEFAULT_LANGUAGE",
        }
    }

    pub const fn is_secret(self) -> bool {
        matches!(self, Self::S3AccessKey | Self::S3SecretKey)
    }

    pub const fn is_s3_only(self) -> bool {
        matches!(
            self,
            Self::S3Profile
                | Self::S3Endpoint
                | Self::S3PublicEndpoint
                | Self::S3Region
                | Self::S3Bucket
                | Self::S3AccessKey
                | Self::S3SecretKey
                | Self::S3ForcePathStyle
                | Self::S3CaFile
                | Self::S3RejectUnauthorized
                | Self::S3MultipartTtlHours
                | Self::S3RequirePartChecksums
        )
    }

    pub const fn is_url(self) -> bool {
        matches!(
            self,
            Self::BaseUrl | Self::S3Endpoint | Self::S3PublicEndpoint
        )
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|variable| variable.name() == name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperatorConfig {
    pub host: IpAddr,
    pub port: u16,
    pub base_url: PublicBaseUrl,
    pub data_dir: PathBuf,
    pub files_dir: FilesDir,
    pub trust_proxy: TrustProxy,
    /// `PALMYRA_ALLOWED_IPS`: the IP addresses the instance may be opened at.
    /// When set it wins over the stored setting; `None` leaves it to the setting.
    pub allowed_ips: Option<Vec<IpNet>>,
    /// `PALMYRA_SETUP_CODE`: the code first-run setup asks for, instead of
    /// one generated at start and printed in the log.
    pub setup_code: Option<Secret<String>>,
    pub log_level: String,
    pub log_format: LogFormat,
    pub storage: StorageConfig,
    pub storage_orphan_reap: bool,
    pub db_read_connections: u8,
    pub db_synchronous: SqliteSynchronous,
    pub zip_max_entries: u32,
    pub job_workers: u16,
    pub shutdown_grace: Duration,
    pub upload_buffer_bytes: u32,
    pub max_concurrent_transfers: u16,
    pub setup_default_language: Option<String>,
}

/// Where uploaded files live. `PALMYRA_FILES_DIR` puts them on their own
/// volume, so a large disk can hold the files while the database stays on a
/// fast one; unset, they live in `files` inside the data directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilesDir {
    pub path: PathBuf,
    /// Set by the operator: then the directory is a mounted volume and must
    /// already exist, the same rule as for the data directory.
    pub configured: bool,
}

impl FilesDir {
    pub const DEFAULT_NAME: &str = "files";

    pub(super) fn resolve(configured: Option<PathBuf>, data_dir: &Path) -> Self {
        match configured {
            Some(path) => Self {
                path,
                configured: true,
            },
            None => Self {
                path: data_dir.join(Self::DEFAULT_NAME),
                configured: false,
            },
        }
    }
}

impl OperatorConfig {
    /// The files directory, when files are kept on local disk; with S3 they
    /// live in the bucket and no files directory is used.
    pub const fn local_files_dir(&self) -> Option<&FilesDir> {
        match self.storage {
            StorageConfig::Local => Some(&self.files_dir),
            StorageConfig::S3(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicBaseUrl {
    url: Url,
    source: PublicBaseUrlSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicBaseUrlSource {
    Configured,
    Defaulted,
}

impl PublicBaseUrl {
    pub(super) const fn configured(url: Url) -> Self {
        Self {
            url,
            source: PublicBaseUrlSource::Configured,
        }
    }

    pub(super) fn defaulted(port: u16) -> Result<Self, url::ParseError> {
        Ok(Self {
            url: Url::parse(&format!("http://localhost:{port}"))?,
            source: PublicBaseUrlSource::Defaulted,
        })
    }

    pub const fn url(&self) -> &Url {
        &self.url
    }

    pub const fn source(&self) -> PublicBaseUrlSource {
        self.source
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustProxy {
    /// The default (`PALMYRA_TRUST_PROXY` unset or `auto`): forwarded client
    /// addresses are read only from Cloudflare's published ranges, and from a
    /// private peer (a tunnel connector or reverse proxy on the network) when
    /// the request names the configured public host.
    Auto,
    /// `off`: forwarded headers are never read.
    Off,
    AllowList(Vec<IpNet>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SqliteSynchronous {
    Full,
    Normal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageConfig {
    Local,
    S3(Box<S3Config>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct S3Config {
    pub profile: S3Profile,
    pub endpoint: Url,
    pub public_endpoint: Option<Url>,
    pub region: String,
    pub bucket: String,
    pub access_key: Secret<String>,
    pub secret_key: Secret<String>,
    pub force_path_style: bool,
    pub ca_file: Option<PathBuf>,
    pub tls_verification: S3TlsVerification,
    pub multipart_ttl: Duration,
    pub require_part_checksums: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum S3Profile {
    Generic,
    Aws,
    Minio,
    R2,
    Rustfs,
    B2,
    Gcs,
    Wasabi,
    Garage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum S3TlsVerification {
    Enabled,
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigWarning {
    BaseUrlDefaulted { effective: Url },
    S3VariablesIgnored { variables: Vec<Variable> },
    S3TlsVerificationDisabled { endpoint: Url },
    UnknownVariable { name: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedConfig {
    pub config: OperatorConfig,
    pub warnings: Vec<ConfigWarning>,
}

impl OperatorConfig {
    pub fn load(source: &EnvironmentSource) -> Result<LoadedConfig, ConfigError> {
        let figment = Figment::from(source);
        let raw = RawEnvironment {
            values: Variable::ALL
                .into_iter()
                .filter_map(|variable| {
                    figment
                        .extract_inner::<String>(variable.name())
                        .ok()
                        .map(|value| (variable, value))
                })
                .collect(),
            not_unicode: source.not_unicode.clone(),
        };
        validate::validate(&raw, &source.unknown)
    }
}

pub struct EnvironmentSource {
    values: Dict,
    not_unicode: Vec<Variable>,
    unknown: Vec<String>,
}

impl EnvironmentSource {
    pub fn from_process() -> Self {
        Self::from_vars(std::env::vars_os())
    }

    pub fn from_vars<I, K, V>(vars: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<OsString>,
        V: Into<OsString>,
    {
        let mut source = Self {
            values: Dict::new(),
            not_unicode: Vec::new(),
            unknown: Vec::new(),
        };
        for (key, value) in vars {
            let key = key.into();
            let key = key.to_string_lossy();
            if !key.starts_with(VARIABLE_PREFIX) {
                continue;
            }
            let Some(variable) = Variable::from_name(&key) else {
                source.unknown.push(key.into_owned());
                continue;
            };
            match value.into().into_string() {
                Ok(text) if text.is_empty() => {}
                Ok(text) => {
                    source
                        .values
                        .insert(variable.name().to_owned(), Value::from(text));
                }
                Err(_) => source.not_unicode.push(variable),
            }
        }
        source.unknown.sort();
        source.unknown.dedup();
        source
    }
}

impl Provider for EnvironmentSource {
    fn metadata(&self) -> Metadata {
        Metadata::named("PALMYRA_* environment variables")
    }

    fn data(&self) -> Result<Map<Profile, Dict>, figment::Error> {
        Ok(Profile::Default.collect(self.values.clone()))
    }
}

pub(super) struct RawEnvironment {
    values: BTreeMap<Variable, String>,
    not_unicode: Vec<Variable>,
}

pub(super) enum RawValue<'a> {
    Absent,
    NotUnicode,
    Text(&'a str),
}

impl RawEnvironment {
    pub(super) fn get(&self, variable: Variable) -> RawValue<'_> {
        if self.not_unicode.contains(&variable) {
            return RawValue::NotUnicode;
        }
        self.values
            .get(&variable)
            .map_or(RawValue::Absent, |text| RawValue::Text(text))
    }

    pub(super) fn is_present(&self, variable: Variable) -> bool {
        !matches!(self.get(variable), RawValue::Absent)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::net::{IpAddr, Ipv4Addr};
    use std::path::PathBuf;
    use std::time::Duration;

    use super::{
        ConfigWarning, EnvironmentSource, FilesDir, LoadedConfig, LogFormat, OperatorConfig,
        PublicBaseUrlSource, S3Profile, S3TlsVerification, SqliteSynchronous, StorageConfig,
        TrustProxy, Variable,
    };
    use crate::config::ConfigError;

    pub(in crate::config) const ACCESS_KEY: &str = "AKIA-access-key-sentinel";
    pub(in crate::config) const SECRET_KEY: &str = "secret-key-sentinel-9f2c";

    pub(in crate::config) const COMPLETE_S3: &[(&str, &str)] = &[
        ("PALMYRA_STORAGE_PROVIDER", "s3"),
        ("PALMYRA_S3_ENDPOINT", "http://minio:9000"),
        ("PALMYRA_S3_REGION", "us-east-1"),
        ("PALMYRA_S3_BUCKET", "palmyra"),
        ("PALMYRA_S3_ACCESS_KEY", ACCESS_KEY),
        ("PALMYRA_S3_SECRET_KEY", SECRET_KEY),
    ];

    pub(in crate::config) fn load(vars: &[(&str, &str)]) -> Result<LoadedConfig, ConfigError> {
        OperatorConfig::load(&EnvironmentSource::from_vars(vars.iter().copied()))
    }

    pub(in crate::config) fn with(
        base: &[(&str, &str)],
        extra: &[(&'static str, &'static str)],
    ) -> Vec<(String, String)> {
        let mut vars: Vec<(String, String)> = base
            .iter()
            .filter(|(key, _)| !extra.iter().any(|(extra_key, _)| extra_key == key))
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        vars.extend(
            extra
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned())),
        );
        vars
    }

    pub(in crate::config) fn load_owned(
        vars: Vec<(String, String)>,
    ) -> Result<LoadedConfig, ConfigError> {
        OperatorConfig::load(&EnvironmentSource::from_vars(vars))
    }

    #[test]
    fn unit_config_defaults() {
        let LoadedConfig { config, warnings } = load(&[]).unwrap();

        assert_eq!(config.host, IpAddr::V4(Ipv4Addr::UNSPECIFIED));
        assert_eq!(config.port, 5487);
        assert_eq!(config.base_url.url().as_str(), "http://localhost:5487/");
        assert_eq!(config.base_url.source(), PublicBaseUrlSource::Defaulted);
        assert_eq!(config.data_dir, PathBuf::from("/data"));
        assert_eq!(
            config.files_dir,
            FilesDir {
                path: PathBuf::from("/data/files"),
                configured: false
            }
        );
        assert_eq!(config.trust_proxy, TrustProxy::Auto);
        assert_eq!(config.log_level, "info");
        assert_eq!(config.log_format, LogFormat::Json);
        assert_eq!(config.storage, StorageConfig::Local);
        assert!(!config.storage_orphan_reap);
        assert_eq!(config.db_read_connections, 4);
        assert_eq!(config.db_synchronous, SqliteSynchronous::Full);
        assert_eq!(config.zip_max_entries, 100_000);
        assert_eq!(config.job_workers, 2);
        assert_eq!(config.shutdown_grace, Duration::from_secs(30));
        assert_eq!(config.upload_buffer_bytes, 262_144);
        assert_eq!(config.max_concurrent_transfers, 3);
        assert_eq!(config.setup_default_language, None);
        assert_eq!(
            warnings,
            vec![ConfigWarning::BaseUrlDefaulted {
                effective: config.base_url.url().clone()
            }]
        );
    }

    #[test]
    fn unit_config_s3_defaults() {
        let config = load(COMPLETE_S3).unwrap().config;
        let StorageConfig::S3(s3) = config.storage else {
            panic!("expected S3 storage");
        };

        assert_eq!(s3.profile, S3Profile::Generic);
        assert_eq!(s3.endpoint.as_str(), "http://minio:9000/");
        assert_eq!(s3.public_endpoint, None);
        assert_eq!(s3.region, "us-east-1");
        assert_eq!(s3.bucket, "palmyra");
        assert_eq!(s3.access_key.expose_secret(), ACCESS_KEY);
        assert_eq!(s3.secret_key.expose_secret(), SECRET_KEY);
        assert!(s3.force_path_style);
        assert_eq!(s3.ca_file, None);
        assert_eq!(s3.tls_verification, S3TlsVerification::Enabled);
        assert_eq!(s3.multipart_ttl, Duration::from_secs(24 * 3_600));
    }

    #[test]
    fn unit_config_accepts_every_explicit_value() {
        let vars = with(
            COMPLETE_S3,
            &[
                ("PALMYRA_HOST", "::1"),
                ("PALMYRA_PORT", "8080"),
                ("PALMYRA_BASE_URL", "https://files.example.com/palmyra"),
                ("PALMYRA_DATA_DIR", "/srv/palmyra"),
                ("PALMYRA_TRUST_PROXY", "10.0.0.0/8, 192.168.1.10"),
                ("PALMYRA_LOG_LEVEL", "palmyra=debug,info"),
                ("PALMYRA_LOG_FORMAT", "pretty"),
                ("PALMYRA_S3_PROFILE", "minio"),
                ("PALMYRA_S3_PUBLIC_ENDPOINT", "https://s3.example.com"),
                ("PALMYRA_S3_FORCE_PATH_STYLE", "false"),
                ("PALMYRA_S3_CA_FILE", "/data/ca.pem"),
                ("PALMYRA_S3_MULTIPART_TTL_HOURS", "48"),
                ("PALMYRA_DB_READ_CONNECTIONS", "16"),
                ("PALMYRA_DB_SYNCHRONOUS", "normal"),
                ("PALMYRA_ZIP_MAX_ENTRIES", "250000"),
                ("PALMYRA_JOB_WORKERS", "4"),
                ("PALMYRA_SHUTDOWN_GRACE_SECS", "60"),
                ("PALMYRA_UPLOAD_BUFFER_BYTES", "524288"),
                ("PALMYRA_MAX_CONCURRENT_TRANSFERS", "2"),
                ("PALMYRA_STORAGE_ORPHAN_REAP", "true"),
                ("PALMYRA_DEFAULT_LANGUAGE", "pt-BR"),
                ("PALMYRA_FILES_DIR", "/mnt/disk2/palmyra"),
            ],
        );
        let LoadedConfig { config, warnings } = load_owned(vars).unwrap();

        assert_eq!(config.host, "::1".parse::<IpAddr>().unwrap());
        assert_eq!(config.port, 8080);
        assert_eq!(
            config.base_url.url().as_str(),
            "https://files.example.com/palmyra"
        );
        assert_eq!(config.base_url.source(), PublicBaseUrlSource::Configured);
        assert_eq!(config.data_dir, PathBuf::from("/srv/palmyra"));
        assert_eq!(
            config.files_dir,
            FilesDir {
                path: PathBuf::from("/mnt/disk2/palmyra"),
                configured: true
            }
        );
        assert_eq!(
            config.trust_proxy,
            TrustProxy::AllowList(vec![
                "10.0.0.0/8".parse().unwrap(),
                "192.168.1.10/32".parse().unwrap()
            ])
        );
        assert_eq!(config.log_level, "palmyra=debug,info");
        assert_eq!(config.log_format, LogFormat::Pretty);
        assert!(config.storage_orphan_reap);
        assert_eq!(config.db_read_connections, 16);
        assert_eq!(config.db_synchronous, SqliteSynchronous::Normal);
        assert_eq!(config.zip_max_entries, 250_000);
        assert_eq!(config.job_workers, 4);
        assert_eq!(config.shutdown_grace, Duration::from_secs(60));
        assert_eq!(config.upload_buffer_bytes, 524_288);
        assert_eq!(config.max_concurrent_transfers, 2);
        assert_eq!(config.setup_default_language.as_deref(), Some("pt-BR"));

        let StorageConfig::S3(s3) = config.storage else {
            panic!("expected S3 storage");
        };
        assert_eq!(s3.profile, S3Profile::Minio);
        assert_eq!(
            s3.public_endpoint.as_ref().map(url::Url::as_str),
            Some("https://s3.example.com/")
        );
        assert!(!s3.force_path_style);
        assert_eq!(s3.ca_file, Some(PathBuf::from("/data/ca.pem")));
        assert_eq!(s3.multipart_ttl, Duration::from_secs(48 * 3_600));
        assert!(warnings.is_empty());
    }

    #[test]
    fn unit_config_choices_ignore_ascii_case() {
        let config = load(&[
            ("PALMYRA_LOG_FORMAT", "PRETTY"),
            ("PALMYRA_DB_SYNCHRONOUS", "Normal"),
            ("PALMYRA_STORAGE_ORPHAN_REAP", "TRUE"),
            ("PALMYRA_TRUST_PROXY", "OFF"),
        ])
        .unwrap()
        .config;

        assert_eq!(config.log_format, LogFormat::Pretty);
        assert_eq!(config.db_synchronous, SqliteSynchronous::Normal);
        assert!(config.storage_orphan_reap);
        assert_eq!(config.trust_proxy, TrustProxy::Off);
    }

    #[test]
    fn unit_config_empty_value_is_unset() {
        let LoadedConfig { config, warnings } =
            load(&[("PALMYRA_BASE_URL", ""), ("PALMYRA_PORT", "")]).unwrap();

        assert_eq!(config.port, 5487);
        assert_eq!(config.base_url.source(), PublicBaseUrlSource::Defaulted);
        assert!(matches!(
            warnings.as_slice(),
            [ConfigWarning::BaseUrlDefaulted { .. }]
        ));
    }

    #[test]
    fn it_base_url_default_localhost_with_warning() {
        let default_port = load(&[]).unwrap();
        assert_eq!(
            default_port.config.base_url.url().as_str(),
            "http://localhost:5487/"
        );
        assert_eq!(
            default_port.warnings,
            vec![ConfigWarning::BaseUrlDefaulted {
                effective: "http://localhost:5487/".parse().unwrap()
            }]
        );

        let custom_port = load(&[("PALMYRA_PORT", "8080")]).unwrap();
        assert_eq!(
            custom_port.config.base_url.url().as_str(),
            "http://localhost:8080/"
        );
        assert_eq!(
            custom_port.config.base_url.source(),
            PublicBaseUrlSource::Defaulted
        );
        assert!(custom_port
            .warnings
            .contains(&ConfigWarning::BaseUrlDefaulted {
                effective: "http://localhost:8080/".parse().unwrap()
            }));

        let configured = load(&[("PALMYRA_BASE_URL", "https://files.example.com")]).unwrap();
        assert_eq!(
            configured.config.base_url.source(),
            PublicBaseUrlSource::Configured
        );
        assert!(!configured
            .warnings
            .iter()
            .any(|warning| matches!(warning, ConfigWarning::BaseUrlDefaulted { .. })));
        assert_eq!(
            super::STARTUP_BASE_URL_DEFAULTED,
            "STARTUP_BASE_URL_DEFAULTED"
        );
    }

    #[test]
    fn unit_config_unknown_palmyra_variables_warned() {
        let LoadedConfig { warnings, .. } = load(&[
            ("PALMYRA_UID", "1000"),
            ("PALMYRA_GID", "1000"),
            ("PALMYRA_PROT", "8080"),
            ("PALMYRA_S3_SECRETKEY", SECRET_KEY),
            ("PALMYRA_port", "8080"),
            ("palmyra_port", "8080"),
            ("HOME", "/root"),
            ("S3_SECRET_KEY", SECRET_KEY),
        ])
        .unwrap();

        let unknown: Vec<&str> = warnings
            .iter()
            .filter_map(|warning| match warning {
                ConfigWarning::UnknownVariable { name } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            unknown,
            [
                "PALMYRA_GID",
                "PALMYRA_PROT",
                "PALMYRA_S3_SECRETKEY",
                "PALMYRA_UID",
                "PALMYRA_port"
            ]
        );
        assert!(!format!("{warnings:?}").contains(SECRET_KEY));
    }

    #[test]
    fn unit_config_uid_gid_are_not_configuration() {
        let config = load(&[("PALMYRA_UID", "1000"), ("PALMYRA_GID", "1000")])
            .unwrap()
            .config;

        assert_eq!(config, load(&[]).unwrap().config);
        assert_eq!(Variable::from_name("PALMYRA_UID"), None);
        assert_eq!(Variable::from_name("PALMYRA_GID"), None);
    }

    #[test]
    fn unit_config_s3_variables_ignored_for_local_storage() {
        let LoadedConfig { config, warnings } = load(&[
            ("PALMYRA_S3_BUCKET", "palmyra"),
            ("PALMYRA_S3_SECRET_KEY", SECRET_KEY),
            ("PALMYRA_S3_PROFILE", "not-a-profile"),
        ])
        .unwrap();

        assert_eq!(config.storage, StorageConfig::Local);
        assert!(warnings.contains(&ConfigWarning::S3VariablesIgnored {
            variables: vec![
                Variable::S3Profile,
                Variable::S3Bucket,
                Variable::S3SecretKey
            ],
        }));
    }

    #[test]
    fn unit_config_s3_tls_verification_disabled_is_warned() {
        let vars = with(COMPLETE_S3, &[("PALMYRA_S3_REJECT_UNAUTHORIZED", "false")]);
        let LoadedConfig { config, warnings } = load_owned(vars).unwrap();

        let StorageConfig::S3(s3) = &config.storage else {
            panic!("expected S3 storage");
        };
        assert_eq!(s3.tls_verification, S3TlsVerification::Disabled);
        assert!(
            warnings.contains(&ConfigWarning::S3TlsVerificationDisabled {
                endpoint: "http://minio:9000".parse().unwrap()
            })
        );
    }

    #[test]
    fn unit_config_never_prints_secrets() {
        let loaded = load(COMPLETE_S3).unwrap();
        let StorageConfig::S3(s3) = &loaded.config.storage else {
            panic!("expected S3 storage");
        };
        let rendered = [
            format!("{loaded:?}"),
            format!("{loaded:#?}"),
            format!("{s3:?}"),
            format!("{:?}", s3.access_key),
            format!("{}", s3.secret_key),
        ];
        for text in &rendered {
            assert!(!text.contains(ACCESS_KEY), "{text}");
            assert!(!text.contains(SECRET_KEY), "{text}");
        }
        assert!(rendered[2].contains("<redacted>"));

        let invalid = with(
            COMPLETE_S3,
            &[
                ("PALMYRA_PORT", "0"),
                (
                    "PALMYRA_S3_ENDPOINT",
                    "https://AKIA-access-key-sentinel:secret-key-sentinel-9f2c@minio:9000?x=1",
                ),
                (
                    "PALMYRA_S3_PUBLIC_ENDPOINT",
                    "https://AKIA-access-key-sentinel@",
                ),
                (
                    "PALMYRA_BASE_URL",
                    "ftp://secret-key-sentinel-9f2c@example.com",
                ),
            ],
        );
        let error = load_owned(invalid).unwrap_err();
        assert_eq!(error.issues().len(), 4);
        for text in [
            format!("{error}"),
            format!("{error:?}"),
            format!("{error:#?}"),
        ] {
            assert!(!text.contains(ACCESS_KEY), "{text}");
            assert!(!text.contains(SECRET_KEY), "{text}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn unit_config_never_prints_non_unicode_secrets() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let mut vars: Vec<(OsString, OsString)> = COMPLETE_S3
            .iter()
            .map(|(key, value)| (OsString::from(key), OsString::from(value)))
            .collect();
        vars.push((
            OsString::from("PALMYRA_S3_SECRET_KEY"),
            OsString::from_vec(b"secret-key-sentinel-9f2c\xff".to_vec()),
        ));
        vars.retain(|(key, value)| key != "PALMYRA_S3_SECRET_KEY" || value.to_str().is_none());

        let error = OperatorConfig::load(&EnvironmentSource::from_vars(vars)).unwrap_err();
        let text = format!("{error} {error:?}");
        assert!(text.contains("PALMYRA_S3_SECRET_KEY (non-UTF-8 value): must be valid UTF-8"));
        assert!(!text.contains(SECRET_KEY));
    }

    #[test]
    fn unit_config_variable_catalog_is_canonical() {
        let names: Vec<&str> = Variable::ALL
            .iter()
            .map(|variable| variable.name())
            .collect();
        assert_eq!(
            names,
            [
                "PALMYRA_HOST",
                "PALMYRA_PORT",
                "PALMYRA_BASE_URL",
                "PALMYRA_DATA_DIR",
                "PALMYRA_FILES_DIR",
                "PALMYRA_TRUST_PROXY",
                "PALMYRA_ALLOWED_IPS",
                "PALMYRA_SETUP_CODE",
                "PALMYRA_LOG_LEVEL",
                "PALMYRA_LOG_FORMAT",
                "PALMYRA_STORAGE_PROVIDER",
                "PALMYRA_S3_PROFILE",
                "PALMYRA_S3_ENDPOINT",
                "PALMYRA_S3_PUBLIC_ENDPOINT",
                "PALMYRA_S3_REGION",
                "PALMYRA_S3_BUCKET",
                "PALMYRA_S3_ACCESS_KEY",
                "PALMYRA_S3_SECRET_KEY",
                "PALMYRA_S3_FORCE_PATH_STYLE",
                "PALMYRA_S3_CA_FILE",
                "PALMYRA_S3_REJECT_UNAUTHORIZED",
                "PALMYRA_S3_MULTIPART_TTL_HOURS",
                "PALMYRA_S3_REQUIRE_PART_CHECKSUMS",
                "PALMYRA_DB_READ_CONNECTIONS",
                "PALMYRA_DB_SYNCHRONOUS",
                "PALMYRA_ZIP_MAX_ENTRIES",
                "PALMYRA_JOB_WORKERS",
                "PALMYRA_SHUTDOWN_GRACE_SECS",
                "PALMYRA_UPLOAD_BUFFER_BYTES",
                "PALMYRA_MAX_CONCURRENT_TRANSFERS",
                "PALMYRA_STORAGE_ORPHAN_REAP",
                "PALMYRA_DEFAULT_LANGUAGE",
            ]
        );
        for variable in Variable::ALL {
            assert_eq!(Variable::from_name(variable.name()), Some(variable));
        }
        let secrets: Vec<Variable> = Variable::ALL
            .into_iter()
            .filter(|variable| variable.is_secret())
            .collect();
        assert_eq!(secrets, [Variable::S3AccessKey, Variable::S3SecretKey]);
    }
}
