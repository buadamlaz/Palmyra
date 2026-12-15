use std::time::Duration;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub const MIN_KEEP_COUNT: u32 = 1;
pub const MAX_KEEP_COUNT: u32 = 100;
pub const DEFAULT_KEEP_COUNT: u32 = 7;

const DAY: u64 = 24 * 60 * 60;

/// How often an automatic backup is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum BackupFrequency {
    Off,
    Daily,
    Weekly,
    Monthly,
}

impl BackupFrequency {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::Off, Self::Daily, Self::Weekly, Self::Monthly]
            .into_iter()
            .find(|frequency| frequency.as_str() == text)
    }

    /// The time between two automatic backups; `None` when they are off.
    /// A month is counted as 30 days.
    pub const fn period(self) -> Option<Duration> {
        match self {
            Self::Off => None,
            Self::Daily => Some(Duration::from_secs(DAY)),
            Self::Weekly => Some(Duration::from_secs(7 * DAY)),
            Self::Monthly => Some(Duration::from_secs(30 * DAY)),
        }
    }
}

/// The automatic backup schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupSchedule {
    pub frequency: BackupFrequency,
    /// How many automatic backups are kept; the oldest beyond it are deleted.
    /// Backups taken by hand are never deleted by the schedule.
    #[schema(minimum = 1, maximum = 100)]
    pub keep_count: u32,
}

impl Default for BackupSchedule {
    fn default() -> Self {
        Self {
            frequency: BackupFrequency::Off,
            keep_count: DEFAULT_KEEP_COUNT,
        }
    }
}

/// One backup archive: a ZIP of `palmyra.db` and `instance.key`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BackupView {
    /// The file name, e.g. `palmyra-backup-20261215T093005Z-auto.zip`.
    pub name: String,
    #[schema(minimum = 0, maximum = 9_007_199_254_740_991_u64)]
    pub size_bytes: u64,
    /// When the backup was taken (UTC).
    pub created_at: String,
    /// Taken by the schedule (`true`) or by an administrator (`false`).
    pub automatic: bool,
}

/// The Backups settings page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BackupOverview {
    pub schedule: BackupSchedule,
    /// Newest first.
    pub backups: Vec<BackupView>,
    /// The folder on the server that holds the backups.
    pub directory: String,
}

#[cfg(test)]
mod tests {
    use super::BackupFrequency;

    #[test]
    fn unit_backup_frequencies_round_trip() {
        for frequency in [
            BackupFrequency::Off,
            BackupFrequency::Daily,
            BackupFrequency::Weekly,
            BackupFrequency::Monthly,
        ] {
            assert_eq!(BackupFrequency::parse(frequency.as_str()), Some(frequency));
        }
        assert_eq!(BackupFrequency::parse("hourly"), None);
        assert_eq!(BackupFrequency::Off.period(), None);
        assert_eq!(
            BackupFrequency::Weekly
                .period()
                .map(|period| period.as_secs()),
            Some(7 * 24 * 60 * 60)
        );
    }
}
