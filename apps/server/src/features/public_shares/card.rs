//! The link card of a public share: the `og:` tags a chat app reads when the
//! link is pasted. Looking at the card never counts a view and never says
//! more than the open page would: a password-protected share says nothing
//! about its files, and a link that is closed, expired, used up or unknown
//! keeps the default tags, so the card does not tell whether it exists.

use std::sync::Arc;

use crate::domain::clock::Clock;
use crate::domain::time::Timestamp;
use crate::features::email::render::{LinkCardText, MailRenderer};
use crate::features::settings::address::PublicAddress;
use crate::features::settings::SettingsHandle;
use crate::infra::db::DbPools;

use super::error::PublicShareError;
use super::model::normalize_alias;
use super::repo;

/// What a link card says about an open share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareCard {
    pub title: String,
    pub description: String,
    /// Absolute URL of the share page.
    pub url: String,
    pub password_protected: bool,
}

#[derive(Clone)]
pub struct LinkCards {
    pools: DbPools,
    clock: Arc<dyn Clock>,
    settings: SettingsHandle,
    address: PublicAddress,
}

impl LinkCards {
    pub fn new(
        pools: DbPools,
        clock: Arc<dyn Clock>,
        settings: SettingsHandle,
        address: PublicAddress,
    ) -> Self {
        Self {
            pools,
            clock,
            settings,
            address,
        }
    }

    async fn lookup(&self, alias: &str) -> Result<Option<ShareCard>, PublicShareError> {
        let Some(alias) = normalize_alias(alias) else {
            return Ok(None);
        };
        let now = Timestamp::try_from(self.clock.now())?;
        let reader = self.pools.reader().executor();
        let Some(share) = repo::find_by_alias(reader, &alias).await? else {
            return Ok(None);
        };
        if !share.open(now) || share.exhausted() {
            return Ok(None);
        }
        let totals;
        let size;
        let expires;
        let single;
        let text = if share.password_hash.is_some() {
            LinkCardText::Protected
        } else {
            totals = repo::card_totals(self.pools.reader().executor(), &share).await?;
            size = human_size(totals.bytes);
            expires = share.expires_at.map(|at| at.to_string());
            single = totals.single_file_name;
            LinkCardText::Open {
                name: share.name.as_deref().or(single.as_deref()),
                file_count: totals.files,
                size: &size,
                expires_at: expires.as_deref(),
                owner_name: share.show_owner.then_some(share.owner_name.as_str()),
            }
        };
        let settings = self.settings.load();
        let lines = MailRenderer::new()
            .render_link_card(settings.default_locale(), &text)
            .map_err(|_| PublicShareError::RepositoryInvariant {
                column: "link_card",
            })?;
        let base = self.address.effective();
        let base = base.as_str().trim_end_matches('/');
        Ok(Some(ShareCard {
            title: lines.title,
            description: lines.description,
            url: format!("{base}/s/{}", share.alias),
            password_protected: share.password_hash.is_some(),
        }))
    }

    /// The card of a share that can be opened now; `None` for any other alias.
    pub async fn share_card(&self, alias: &str) -> Option<ShareCard> {
        match self.lookup(alias).await {
            Ok(card) => card,
            Err(error) => {
                tracing::warn!(
                    error_kind = error.kind(),
                    "the link card could not be built"
                );
                None
            }
        }
    }
}

/// `1.2 GiB`, in the units the web app uses.
fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut value = bytes;
    let mut unit = 0;
    let mut tenths = 0;
    while value >= 1024 && unit + 1 < UNITS.len() {
        tenths = (value % 1024) * 10 / 1024;
        value /= 1024;
        unit += 1;
    }
    if unit == 0 || value >= 100 || tenths == 0 {
        format!("{value} {}", UNITS[unit])
    } else {
        format!("{value}.{tenths} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::human_size;

    #[test]
    fn unit_link_card_size_reads_like_the_web_app() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1024), "1 KiB");
        assert_eq!(human_size(1536), "1.5 KiB");
        assert_eq!(human_size(1_288_490_189), "1.1 GiB");
        assert_eq!(human_size(150 * 1024 * 1024), "150 MiB");
    }
}
