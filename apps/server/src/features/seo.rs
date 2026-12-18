//! The head of the public pages: the title, the link card and what search
//! engines may do with the page, from the live settings.
//!
//! Only the home page and open shares without a password can be listed, and
//! only while the administrator allows it. Every other page says `noindex`.

use std::sync::Arc;

use crate::features::branding::model::BrandingAsset;
use crate::features::branding::service::public_url;
use crate::features::public_shares::LinkCards;
use crate::features::settings::address::PublicAddress;
use crate::features::settings::model::AppSettings;
use crate::features::settings::SettingsHandle;
use crate::infra::http::shell::{PagePath, PageSource, Robots, ShellPage, ShellPageSource};

pub struct PageHeads {
    settings: SettingsHandle,
    address: PublicAddress,
    cards: LinkCards,
}

impl PageHeads {
    pub fn source(
        settings: SettingsHandle,
        address: PublicAddress,
        cards: LinkCards,
    ) -> ShellPageSource {
        ShellPageSource(Arc::new(Self {
            settings,
            address,
            cards,
        }))
    }

    fn site_page(&self, settings: &AppSettings, base: &str) -> ShellPage {
        let name = settings.app_name();
        let title = settings.seo.title.as_deref().unwrap_or(name);
        let mut page = ShellPage::site(name, title, settings.app_description());
        page.image = public_url(&settings.branding, BrandingAsset::Cover)
            .map(|path| format!("{base}{path}"));
        page
    }
}

#[async_trait::async_trait]
impl PageSource for PageHeads {
    async fn page(&self, path: &PagePath) -> ShellPage {
        let card = match path {
            PagePath::Share(alias) => self.cards.share_card(alias).await,
            PagePath::Home | PagePath::Other => None,
        };
        let settings = self.settings.load();
        let base = self.address.effective();
        let base = base.as_str().trim_end_matches('/');
        let mut page = self.site_page(&settings, base);
        // The sign-in form and the test in Settings both show the widget.
        page.captcha = settings.captcha.keys().map(|keys| keys.provider);
        let seo = &settings.seo;
        if *path == PagePath::Home {
            page.url = Some(format!("{base}/"));
            page.verification.clone_from(&seo.verification_code);
            // Without a public home page, `/` only leads to the sign-in page.
            if settings.setup_completed() && settings.general.home_page_enabled {
                // Only here: the address of every other public page is a secret
                // link, which must not reach Google.
                page.analytics.clone_from(&seo.analytics_id);
                page.robots = Robots {
                    index: seo.home_index,
                    follow: seo.home_follow,
                };
            }
        }
        if let Some(card) = card {
            if !card.password_protected {
                page.robots = Robots {
                    index: seo.share_index,
                    follow: seo.share_follow,
                };
            }
            // A listed share is found by its own name.
            if page.robots.index {
                page.title = format!("{} · {}", card.title, page.site_name);
                page.description.clone_from(&card.description);
            }
            page.card_title = card.title;
            page.card_description = card.description;
            page.url = Some(card.url);
        }
        page
    }
}
