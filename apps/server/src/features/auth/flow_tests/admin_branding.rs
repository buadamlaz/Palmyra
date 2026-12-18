use http::header::{CACHE_CONTROL, ETAG, IF_NONE_MATCH};

use super::profile::{assert_code, Call};
use super::*;
use crate::features::branding::image::fixtures::{jpeg, png, webp_lossless};
use crate::features::branding::model::BundledAsset;

const LOGO: &str = "/api/v1/admin/branding/logo";
const COVER: &str = "/api/v1/admin/branding/cover";
const PUBLIC_COVER: &str = "/api/v1/public/branding/cover";
const PUBLIC_LOGO: &str = "/api/v1/public/branding/logo";
const PUBLIC_FAVICON: &str = "/api/v1/public/branding/favicon";
const BOOTSTRAP: &str = "/api/v1/bootstrap";
const ONE_MIB: usize = 1024 * 1024;

type ObjectRow = (String, String, String);

impl Stack {
    async fn put_logo(&self, creds: &Credentials, content_type: &str, bytes: Vec<u8>) -> Fetched {
        self.put_image(LOGO, creds, content_type, bytes).await
    }

    async fn put_image(
        &self,
        route: &str,
        creds: &Credentials,
        content_type: &str,
        bytes: Vec<u8>,
    ) -> Fetched {
        self.clock.advance(Duration::from_secs(1));
        let request = Request::builder()
            .method(Method::PUT)
            .uri(route)
            .header(CONTENT_TYPE, content_type)
            .header(ORIGIN, BASE_URL)
            .header(
                COOKIE,
                format!(
                    "palmyra_session={}; palmyra_csrf={}",
                    creds.session, creds.csrf
                ),
            )
            .header(CSRF_HEADER, &creds.csrf)
            .body(Body::from(bytes))
            .unwrap();
        self.send(with_peer(request, 10)).await
    }

    async fn reset_logo(&self, creds: &Credentials) -> Fetched {
        self.reset_image(LOGO, creds).await
    }

    async fn reset_image(&self, route: &str, creds: &Credentials) -> Fetched {
        self.clock.advance(Duration::from_secs(1));
        let mut call = Call::new(Method::DELETE, route, creds);
        call.content_type = None;
        self.call(call, 10).await
    }

    async fn public_asset(&self, path: &str, if_none_match: Option<&str>) -> Fetched {
        let mut builder = Request::builder().method(Method::GET).uri(path);
        if let Some(etag) = if_none_match {
            builder = builder.header(IF_NONE_MATCH, etag);
        }
        self.send(with_peer(builder.body(Body::empty()).unwrap(), 30))
            .await
    }

    async fn branding_objects(&self) -> Vec<ObjectRow> {
        sqlx::query_as(
            "SELECT o.id, o.state, o.object_key FROM storage_objects o
              WHERE o.object_key LIKE 'branding/%' ORDER BY o.object_key",
        )
        .fetch_all(self.pools.reader().executor())
        .await
        .unwrap()
    }

    async fn current_branding_rows(&self) -> Vec<(String, String, String, i64, i64)> {
        sqlx::query_as(
            "SELECT b.kind, b.mime_type, b.storage_object_id, b.width, b.height
               FROM branding_assets b WHERE b.is_current = 1 ORDER BY b.kind",
        )
        .fetch_all(self.pools.reader().executor())
        .await
        .unwrap()
    }

    async fn branding_audit(&self) -> Vec<(String, Option<String>, String)> {
        sqlx::query_as(
            "SELECT action, actor_user_id, metadata_json FROM audit_events
              WHERE action LIKE 'BRANDING_%' ORDER BY occurred_at, id",
        )
        .fetch_all(self.pools.reader().executor())
        .await
        .unwrap()
    }

    async fn queued_branding_deletions(&self) -> Vec<(String, String)> {
        sqlx::query_as(
            "SELECT storage_object_id, reason FROM file_deletion_queue ORDER BY storage_object_id",
        )
        .fetch_all(self.pools.reader().executor())
        .await
        .unwrap()
    }
}

fn bundled(asset: BundledAsset) -> Bytes {
    asset.load().unwrap().bytes
}

#[tokio::test]
async fn it_branding_logo_upload_serves_logo_and_favicon_and_reset_restores_defaults() {
    let root = TempDir::new().unwrap();
    let clock = TestClock::new(START);
    let stack = Stack::start(root.path(), &clock).await;
    let (admin, admin_id) = stack.settings_admin().await;

    let default_logo = stack.public_asset(PUBLIC_LOGO, None).await;
    assert_eq!(default_logo.status, StatusCode::OK);
    assert_eq!(default_logo.body, bundled(BundledAsset::Logo));
    let default_etag = default_logo.headers[ETAG].to_str().unwrap().to_owned();

    let first = png(512, 128);
    let uploaded = stack.put_logo(&admin, "image/png", first.clone()).await;
    assert_eq!(uploaded.status, StatusCode::OK, "{}", uploaded.text());
    assert_eq!(uploaded.headers[CACHE_CONTROL], "no-store");
    let view = uploaded.json();
    assert_eq!(view["logoMode"], "custom");
    assert_eq!(view["faviconMode"], "custom");
    let logo_url = view["logoUrl"].as_str().unwrap().to_owned();
    let favicon_url = view["faviconUrl"].as_str().unwrap().to_owned();
    let (path, version) = logo_url.split_once("?v=").unwrap();
    assert_eq!(path, PUBLIC_LOGO);
    assert_eq!(version.len(), 16);
    assert!(version.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(favicon_url, format!("{PUBLIC_FAVICON}?v={version}"));

    for url in [&logo_url, &favicon_url] {
        let served = stack.public_asset(url, Some(&default_etag)).await;
        assert_eq!(served.status, StatusCode::OK, "{url}");
        assert_eq!(served.body.as_ref(), first.as_slice());
        assert_eq!(served.headers[CONTENT_TYPE], "image/png");
        assert_ne!(served.headers[ETAG].to_str().unwrap(), default_etag);
    }
    let logo_etag = stack.public_asset(PUBLIC_LOGO, None).await.headers[ETAG]
        .to_str()
        .unwrap()
        .to_owned();
    let favicon_etag = stack.public_asset(PUBLIC_FAVICON, None).await.headers[ETAG]
        .to_str()
        .unwrap()
        .to_owned();
    assert_ne!(logo_etag, favicon_etag);
    assert_eq!(
        stack
            .public_asset(PUBLIC_LOGO, Some(&logo_etag))
            .await
            .status,
        StatusCode::NOT_MODIFIED
    );

    let bootstrap = stack.get(BOOTSTRAP, None, 31).await.json();
    assert_eq!(bootstrap["logoUrl"], json!(logo_url));
    assert_eq!(bootstrap["faviconUrl"], json!(favicon_url));
    let settings = stack
        .settings_call(Method::GET, None, &admin, None, 10)
        .await
        .json();
    assert_eq!(settings["branding"], view);

    let rows = stack.current_branding_rows().await;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows.iter()
            .map(|row| (row.0.as_str(), row.1.as_str(), row.3, row.4))
            .collect::<Vec<_>>(),
        [
            ("favicon", "image/png", 512, 128),
            ("logo", "image/png", 512, 128)
        ]
    );
    assert_ne!(rows[0].2, rows[1].2);
    let first_objects = stack.branding_objects().await;
    assert_eq!(first_objects.len(), 2);
    assert!(first_objects.iter().all(|(_, state, _)| state == "active"));
    assert_eq!(
        stack
            .stored_setting("logo_mode")
            .await
            .unwrap()
            .1
            .as_deref(),
        Some(admin_id.as_str())
    );

    let second = webp_lossless(64, 64);
    let replaced = stack.put_logo(&admin, "image/webp", second.clone()).await;
    assert_eq!(replaced.status, StatusCode::OK, "{}", replaced.text());
    let replaced_url = replaced.json()["logoUrl"].as_str().unwrap().to_owned();
    assert_ne!(replaced_url, logo_url);
    let served = stack
        .public_asset(PUBLIC_FAVICON, Some(&favicon_etag))
        .await;
    assert_eq!(served.status, StatusCode::OK);
    assert_eq!(served.body.as_ref(), second.as_slice());
    assert_eq!(served.headers[CONTENT_TYPE], "image/webp");
    assert_ne!(served.headers[ETAG].to_str().unwrap(), favicon_etag);

    let objects = stack.branding_objects().await;
    assert_eq!(objects.len(), 4);
    for (id, state, _) in &objects {
        let old = first_objects.iter().any(|(first, _, _)| first == id);
        assert_eq!(state, if old { "tombstoned" } else { "active" }, "{id}");
    }
    let queued = stack.queued_branding_deletions().await;
    let mut expected: Vec<(String, String)> = first_objects
        .iter()
        .map(|(id, _, _)| (id.clone(), "branding_replaced".to_owned()))
        .collect();
    expected.sort();
    assert_eq!(queued, expected);
    assert_eq!(
        sqlx::query_as::<_, (i64,)>("SELECT COUNT(*) FROM branding_assets")
            .fetch_one(stack.pools.reader().executor())
            .await
            .unwrap()
            .0,
        2
    );

    let reset = stack.reset_logo(&admin).await;
    assert_eq!(reset.status, StatusCode::OK, "{}", reset.text());
    assert_eq!(
        reset.json(),
        json!({
            "logoMode": "default",
            "faviconMode": "default",
            "logoUrl": PUBLIC_LOGO,
            "faviconUrl": PUBLIC_FAVICON,
            "coverMode": "default",
            "coverUrl": PUBLIC_COVER,
        })
    );
    let logo = stack.public_asset(PUBLIC_LOGO, None).await;
    assert_eq!(logo.body, bundled(BundledAsset::Logo));
    let favicon = stack.public_asset(PUBLIC_FAVICON, None).await;
    assert_eq!(favicon.body, bundled(BundledAsset::Favicon));
    assert!(stack.current_branding_rows().await.is_empty());
    assert!(stack
        .branding_objects()
        .await
        .iter()
        .all(|(_, state, _)| state == "tombstoned"));
    assert_eq!(stack.queued_branding_deletions().await.len(), 4);
    let bootstrap = stack.get(BOOTSTRAP, None, 31).await.json();
    assert_eq!(bootstrap["logoUrl"], json!(PUBLIC_LOGO));
    assert_eq!(bootstrap["faviconUrl"], json!(PUBLIC_FAVICON));

    let again = stack.reset_logo(&admin).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.text());
    assert_eq!(again.json(), reset.json());

    let audit = stack.branding_audit().await;
    assert_eq!(
        audit
            .iter()
            .map(|(action, actor, _)| (action.as_str(), actor.as_deref()))
            .collect::<Vec<_>>(),
        [
            ("BRANDING_LOGO_CHANGED", Some(admin_id.as_str())),
            ("BRANDING_LOGO_CHANGED", Some(admin_id.as_str())),
            ("BRANDING_LOGO_RESET", Some(admin_id.as_str())),
        ]
    );
    let changed: Value = serde_json::from_str(&audit[0].2).unwrap();
    assert_eq!(
        changed,
        json!({
            "mime_type": "image/png",
            "width": 512,
            "height": 128,
            "size_bytes": first.len(),
            "version": version,
        })
    );
    let reset_metadata: Value = serde_json::from_str(&audit[2].2).unwrap();
    assert_eq!(reset_metadata, json!({ "retired_objects": 2 }));
}

#[tokio::test]
async fn it_branding_logo_upload_refuses_unsafe_or_invalid_images() {
    let root = TempDir::new().unwrap();
    let clock = TestClock::new(START);
    let stack = Stack::start(root.path(), &clock).await;
    let (admin, _) = stack.settings_admin().await;

    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>".to_vec();
    for content_type in [
        "image/svg+xml",
        "text/html",
        "application/octet-stream",
        "image/gif",
    ] {
        let refused = stack.put_logo(&admin, content_type, svg.clone()).await;
        assert_code(
            &refused,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "UNSUPPORTED_MEDIA_TYPE",
        );
    }
    let disguised = stack.put_logo(&admin, "image/png", svg).await;
    assert_code(
        &disguised,
        StatusCode::UNPROCESSABLE_ENTITY,
        "BRANDING_IMAGE_INVALID",
    );
    assert_eq!(disguised.json()["error"]["details"]["reason"], "unreadable");

    let mismatched = stack.put_logo(&admin, "image/png", jpeg(64, 64)).await;
    assert_code(
        &mismatched,
        StatusCode::UNPROCESSABLE_ENTITY,
        "BRANDING_IMAGE_INVALID",
    );
    assert_eq!(
        mismatched.json()["error"]["details"],
        json!({ "reason": "type_mismatch", "detected": "image/jpeg" })
    );

    let huge = stack.put_logo(&admin, "image/png", png(4096, 64)).await;
    assert_code(
        &huge,
        StatusCode::UNPROCESSABLE_ENTITY,
        "BRANDING_IMAGE_DIMENSIONS_INVALID",
    );
    assert_eq!(
        huge.json()["error"]["details"],
        json!({ "width": 4096, "height": 64, "minPixels": 16, "maxPixels": 2048 })
    );
    let tiny = stack.put_logo(&admin, "image/jpeg", jpeg(8, 8)).await;
    assert_code(
        &tiny,
        StatusCode::UNPROCESSABLE_ENTITY,
        "BRANDING_IMAGE_DIMENSIONS_INVALID",
    );

    let mut oversized = png(64, 64);
    oversized.resize(ONE_MIB + 1, 0);
    let too_large = stack.put_logo(&admin, "image/png", oversized).await;
    assert_code(
        &too_large,
        StatusCode::PAYLOAD_TOO_LARGE,
        "BRANDING_IMAGE_TOO_LARGE",
    );
    assert_eq!(
        too_large.json()["error"]["details"]["maxBytes"],
        json!(ONE_MIB)
    );
    let mut at_limit = png(64, 64);
    at_limit.resize(ONE_MIB, 0);
    let accepted = stack.put_logo(&admin, "image/png", at_limit).await;
    assert_eq!(accepted.status, StatusCode::OK, "{}", accepted.text());
    assert_eq!(stack.branding_objects().await.len(), 2);
}

#[tokio::test]
async fn it_branding_logo_routes_require_an_admin_and_csrf() {
    let root = TempDir::new().unwrap();
    let clock = TestClock::new(START);
    let stack = Stack::start(root.path(), &clock).await;
    let (admin, _) = stack.settings_admin().await;
    let user = stack.settings_user("ordinary", 12).await;

    let forbidden = stack.put_logo(&user, "image/png", png(64, 64)).await;
    assert_code(&forbidden, StatusCode::FORBIDDEN, "FORBIDDEN");
    let reset = stack.reset_logo(&user).await;
    assert_code(&reset, StatusCode::FORBIDDEN, "FORBIDDEN");

    let no_csrf = Credentials {
        session: admin.session.clone(),
        csrf: String::new(),
    };
    let refused = stack.put_logo(&no_csrf, "image/png", png(64, 64)).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text());

    let anonymous = stack
        .send(with_peer(
            Request::builder()
                .method(Method::DELETE)
                .uri(LOGO)
                .header(ORIGIN, BASE_URL)
                .body(Body::empty())
                .unwrap(),
            40,
        ))
        .await;
    assert!(
        matches!(
            anonymous.status,
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
        ),
        "{}",
        anonymous.text()
    );

    assert!(stack.branding_objects().await.is_empty());
    assert!(stack.branding_audit().await.is_empty());
    assert_eq!(
        stack.get(BOOTSTRAP, None, 31).await.json()["logoUrl"],
        json!(PUBLIC_LOGO)
    );
}

#[tokio::test]
async fn it_branding_cover_is_the_upload_or_the_bundled_picture() {
    let root = TempDir::new().unwrap();
    let clock = TestClock::new(START);
    let stack = Stack::start(root.path(), &clock).await;
    let (admin, admin_id) = stack.settings_admin().await;
    let user = stack.settings_user("ordinary", 12).await;

    let default = stack.public_asset(PUBLIC_COVER, None).await;
    assert_eq!(default.status, StatusCode::OK);
    assert_eq!(default.headers[CONTENT_TYPE], "image/jpeg");
    assert_eq!(default.body, bundled(BundledAsset::Cover));

    let picture = jpeg(1200, 630);
    let forbidden = stack
        .put_image(COVER, &user, "image/jpeg", picture.clone())
        .await;
    assert_code(&forbidden, StatusCode::FORBIDDEN, "FORBIDDEN");
    let small = stack
        .put_image(COVER, &admin, "image/jpeg", jpeg(600, 315))
        .await;
    assert_code(
        &small,
        StatusCode::UNPROCESSABLE_ENTITY,
        "BRANDING_IMAGE_DIMENSIONS_INVALID",
    );
    assert_eq!(
        small.json()["error"]["details"],
        json!({ "width": 600, "height": 315, "requiredWidth": 1200, "requiredHeight": 630 })
    );
    assert!(stack.branding_objects().await.is_empty());

    // The cover and the logo are independent of each other.
    let logo = stack.put_logo(&admin, "image/png", png(64, 64)).await;
    assert_eq!(logo.status, StatusCode::OK, "{}", logo.text());
    let uploaded = stack
        .put_image(COVER, &admin, "image/jpeg", picture.clone())
        .await;
    assert_eq!(uploaded.status, StatusCode::OK, "{}", uploaded.text());
    let view = uploaded.json();
    assert_eq!(view["coverMode"], "custom");
    assert_eq!(view["logoMode"], "custom");
    let url = view["coverUrl"].as_str().unwrap().to_owned();
    assert!(url.starts_with(&format!("{PUBLIC_COVER}?v=")), "{url}");
    let served = stack.public_asset(&url, None).await;
    assert_eq!(served.body.as_ref(), picture.as_slice());

    let reset = stack.reset_image(COVER, &admin).await;
    assert_eq!(reset.status, StatusCode::OK, "{}", reset.text());
    assert_eq!(reset.json()["coverMode"], "default");
    assert_eq!(reset.json()["coverUrl"], PUBLIC_COVER);
    assert_eq!(reset.json()["logoUrl"], view["logoUrl"]);
    assert_eq!(
        stack.public_asset(PUBLIC_COVER, None).await.body,
        bundled(BundledAsset::Cover)
    );
    assert_eq!(stack.current_branding_rows().await.len(), 2);
    let again = stack.reset_image(COVER, &admin).await;
    assert_eq!(again.json(), reset.json());

    let audit = stack.branding_audit().await;
    assert_eq!(
        audit
            .iter()
            .map(|(action, actor, _)| (action.as_str(), actor.as_deref()))
            .collect::<Vec<_>>(),
        [
            ("BRANDING_LOGO_CHANGED", Some(admin_id.as_str())),
            ("BRANDING_COVER_CHANGED", Some(admin_id.as_str())),
            ("BRANDING_COVER_RESET", Some(admin_id.as_str())),
        ]
    );
}
