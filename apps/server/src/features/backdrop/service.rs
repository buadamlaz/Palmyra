use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde::Deserialize;

use crate::domain::clock::Clock;
use crate::features::identity_providers::http_client::{FetchFailure, ProviderHttpClient};

/// Where the picture of the day is listed. `n=1` is today's picture only.
pub const BING_ARCHIVE: &str =
    "https://www.bing.com/HPImageArchive.aspx?format=js&idx=0&n=1&mkt=en-US";
const BING_ORIGIN: &str = "https://www.bing.com";
/// A full-HD JPEG is about 0.3–1 MiB; anything far past that is refused.
pub const IMAGE_LIMIT_BYTES: usize = 8 * 1024 * 1024;
/// A picture is kept this long before a newer one is fetched.
pub const FRESH_FOR: Duration = Duration::from_secs(6 * 60 * 60);
/// After a failed fetch the next try waits this long; the default photo shows meanwhile.
pub const RETRY_AFTER: Duration = Duration::from_secs(30 * 60);

/// The picture currently served.
#[derive(Debug, Clone)]
pub struct Backdrop {
    pub image: Bytes,
    /// Bing's `startdate` (`YYYYMMDD`): changes with the picture, used as the ETag.
    pub date: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackdropFailure {
    Fetch(FetchFailure),
    /// The listing or the image was not what Bing serves.
    Unexpected,
}

impl BackdropFailure {
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Fetch(failure) => failure.code(),
            Self::Unexpected => "unexpected_response",
        }
    }
}

#[derive(Default)]
struct State {
    current: Option<Backdrop>,
    fetched_at: Option<Instant>,
    failed_at: Option<Instant>,
}

struct Inner {
    /// `None` keeps the server offline: tests and instances that never fetch.
    source: Option<String>,
    client: ProviderHttpClient,
    clock: Arc<dyn Clock>,
    state: RwLock<State>,
    refreshing: AtomicBool,
}

/// Keeps one picture in memory and refreshes it in the background when a
/// visitor asks for it and it is stale. No visitor ever waits on Bing.
#[derive(Clone)]
pub struct BackdropService {
    inner: Arc<Inner>,
}

impl BackdropService {
    pub fn bing(clock: Arc<dyn Clock>) -> Self {
        Self::new(Some(BING_ARCHIVE.to_owned()), clock)
    }

    /// A service that never fetches: the web app always shows its default photo.
    #[cfg(test)]
    pub fn offline(clock: Arc<dyn Clock>) -> Self {
        Self::new(None, clock)
    }

    pub fn new(source: Option<String>, clock: Arc<dyn Clock>) -> Self {
        Self {
            inner: Arc::new(Inner {
                source,
                client: ProviderHttpClient::with_response_limit(IMAGE_LIMIT_BYTES),
                clock,
                state: RwLock::new(State::default()),
                refreshing: AtomicBool::new(false),
            }),
        }
    }

    /// The picture to serve now, if one was fetched; starts a refresh when it is due.
    pub fn current(&self) -> Option<Backdrop> {
        self.refresh_if_due();
        self.read().current.clone()
    }

    /// Starts one background fetch when the picture is missing or stale and no
    /// fetch is running or recently failed.
    pub fn refresh_if_due(&self) {
        if self.inner.source.is_none() || !self.due() {
            return;
        }
        if self.inner.refreshing.swap(true, Ordering::AcqRel) {
            return;
        }
        let service = self.clone();
        tokio::spawn(async move {
            let outcome = service.refresh().await;
            service.inner.refreshing.store(false, Ordering::Release);
            if let Err(failure) = outcome {
                tracing::info!(
                    error_kind = failure.kind(),
                    "the receive-page photo could not be fetched; the default photo is shown"
                );
            }
        });
    }

    fn due(&self) -> bool {
        let now = self.inner.clock.monotonic();
        let state = self.read();
        if state
            .failed_at
            .is_some_and(|failed| now.saturating_duration_since(failed) < RETRY_AFTER)
        {
            return false;
        }
        state
            .fetched_at
            .is_none_or(|fetched| now.saturating_duration_since(fetched) >= FRESH_FOR)
    }

    /// Fetches today's picture and keeps it; on failure the previous one stays.
    pub async fn refresh(&self) -> Result<(), BackdropFailure> {
        let Some(source) = self.inner.source.as_deref() else {
            return Ok(());
        };
        let outcome = self.fetch(source).await;
        let now = self.inner.clock.monotonic();
        let mut state = self
            .inner
            .state
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        match outcome {
            Ok(backdrop) => {
                state.current = Some(backdrop);
                state.fetched_at = Some(now);
                state.failed_at = None;
                Ok(())
            }
            Err(failure) => {
                state.failed_at = Some(now);
                Err(failure)
            }
        }
    }

    async fn fetch(&self, source: &str) -> Result<Backdrop, BackdropFailure> {
        let listing = self
            .inner
            .client
            .document(source)
            .await
            .map_err(BackdropFailure::Fetch)?;
        let picture = parse_listing(&listing.body).ok_or(BackdropFailure::Unexpected)?;
        let image = self
            .inner
            .client
            .document(&picture.image_url)
            .await
            .map_err(BackdropFailure::Fetch)?;
        if !is_jpeg(&image.body) {
            return Err(BackdropFailure::Unexpected);
        }
        Ok(Backdrop {
            image: image.body,
            date: picture.date,
        })
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, State> {
        self.inner
            .state
            .read()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Deserialize)]
struct Listing {
    images: Vec<ListedImage>,
}

#[derive(Deserialize)]
struct ListedImage {
    startdate: String,
    urlbase: String,
}

#[derive(Debug, PartialEq, Eq)]
struct Picture {
    image_url: String,
    date: String,
}

/// Reads Bing's listing; only a plain `/th?id=…` path on bing.com is accepted,
/// so the listing cannot point the server anywhere else.
fn parse_listing(body: &[u8]) -> Option<Picture> {
    let listing: Listing = serde_json::from_slice(body).ok()?;
    let image = listing.images.into_iter().next()?;
    let id = image.urlbase.strip_prefix("/th?id=")?;
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    if id.is_empty() || id.len() > 200 || !id.chars().all(plain) {
        return None;
    }
    if image.startdate.len() != 8 || !image.startdate.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(Picture {
        image_url: format!("{BING_ORIGIN}/th?id={id}_1920x1080.jpg"),
        date: image.startdate,
    })
}

fn is_jpeg(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xD8, 0xFF])
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTING: &str = r#"{"images":[{"startdate":"20261215","urlbase":"/th?id=OHR.Snowy_EN-US123","copyright":"A snowy hill (© Someone)"}]}"#;

    #[test]
    fn unit_backdrop_listing_builds_a_bing_image_url() {
        assert_eq!(
            parse_listing(LISTING.as_bytes()),
            Some(Picture {
                image_url: "https://www.bing.com/th?id=OHR.Snowy_EN-US123_1920x1080.jpg".to_owned(),
                date: "20261215".to_owned(),
            })
        );
    }

    #[test]
    fn unit_backdrop_listing_refuses_anything_but_a_plain_bing_path() {
        for urlbase in [
            "//evil.test/th?id=x",
            "/th?id=x&w=1",
            "/th?id=../x",
            "/th?id=",
            "https://evil.test/x",
            "/other?id=x",
        ] {
            let body =
                format!(r#"{{"images":[{{"startdate":"20261215","urlbase":"{urlbase}"}}]}}"#);
            assert_eq!(parse_listing(body.as_bytes()), None, "{urlbase}");
        }
        assert_eq!(parse_listing(br#"{"images":[]}"#), None);
        assert_eq!(parse_listing(b"not json"), None);
        let bad_date = r#"{"images":[{"startdate":"2026-12-15","urlbase":"/th?id=x"}]}"#;
        assert_eq!(parse_listing(bad_date.as_bytes()), None);
    }

    #[test]
    fn unit_backdrop_only_a_jpeg_is_kept() {
        assert!(is_jpeg(&[0xFF, 0xD8, 0xFF, 0xE0, 0]));
        assert!(!is_jpeg(b"<html>"));
        assert!(!is_jpeg(&[]));
    }
}
