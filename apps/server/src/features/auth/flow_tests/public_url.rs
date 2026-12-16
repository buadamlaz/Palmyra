use http::header::HOST;

use super::admin_providers::oidc_body;
use super::folders::HOST_A;
use super::profile::{assert_code, Call};
use super::tus::{header, upload_id_of};
use super::*;
use crate::app::lifecycle::data_dir::DataDir;
use crate::cli::admin::{reset_network, NETWORK_RESET_ACTOR};
use crate::cli::error::CliError;
use crate::features::identity_providers::test_support::FakeIdp;
use crate::infra::db::InstanceLock;

const NETWORK: &str = "/api/v1/admin/settings/network";
const BOOTSTRAP: &str = "/api/v1/bootstrap";
const PROVIDERS: &str = "/api/v1/auth/providers";
const INVITES: &str = "/api/v1/admin/invites";
const FORGOT: &str = "/api/v1/auth/password/forgot";
const LAN_ADDRESS: &str = "192.168.1.50";
const LAN_HOST: &str = "192.168.1.50:5487";
const LAN_ORIGIN: &str = "http://192.168.1.50:5487";
const SHARE_HOST: &str = "share.example.test";
const SHARE_ORIGIN: &str = "https://share.example.test";

type PublicUrlAudit = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
);

impl Stack {
    /// A stack without `PALMYRA_BASE_URL`, its `public_url` setting already
    /// set to the address every helper sends from.
    async fn start_unlocked(root: &Path, clock: &TestClock) -> Self {
        let stack =
            Self::start_configured(root, clock, Routes::new(), &[("PALMYRA_BASE_URL", "")]).await;
        stack.store_public_url(Some(BASE_URL)).await;
        stack
    }

    async fn store_public_url(&self, url: Option<&str>) {
        match url {
            Some(url) => {
                self.execute(&format!(
                    "INSERT INTO app_settings (key, group_name, value_type, value_json, is_secret,
                                               key_version, updated_at, updated_by)
                     VALUES ('public_url', 'general', 'string', '\"{url}\"', 0, 1,
                             '2026-09-25T12:00:00.000Z', NULL)
                     ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json"
                ))
                .await;
            }
            None => {
                self.execute("DELETE FROM app_settings WHERE key = 'public_url'")
                    .await;
            }
        }
        self.settings.reload().await.unwrap();
    }

    async fn at(&self, call: Call<'_>, host: &str) -> Fetched {
        self.call(
            Call {
                host: Some(host),
                ..call
            },
            10,
        )
        .await
    }

    async fn anonymous_at(
        &self,
        method: Method,
        path: &str,
        host: &str,
        body: Option<&Value>,
    ) -> Fetched {
        let mut builder = Request::builder()
            .method(method)
            .uri(path)
            .header(HOST, host);
        if let Some(origin) = origin_of(host) {
            builder = builder.header(ORIGIN, origin);
        }
        let body = match body {
            Some(body) => {
                builder = builder.header(CONTENT_TYPE, "application/json");
                Body::from(body.to_string())
            }
            None => Body::empty(),
        };
        self.send(with_peer(builder.body(body).unwrap(), 20)).await
    }

    async fn public_url_audit(&self) -> Vec<PublicUrlAudit> {
        sqlx::query_as(
            "SELECT actor_type, actor_user_id, actor_label, target_id, metadata_json
               FROM audit_events WHERE action = 'PUBLIC_URL_CHANGED' ORDER BY id",
        )
        .fetch_all(self.pools.reader().executor())
        .await
        .unwrap()
    }
}

fn origin_of(host: &str) -> Option<&'static str> {
    match host {
        LAN_HOST => Some(LAN_ORIGIN),
        SHARE_HOST => Some(SHARE_ORIGIN),
        "files.example.test" => Some(BASE_URL),
        _ => None,
    }
}

fn network_patch<'a>(creds: &'a Credentials, body: &Value, origin: &'a str) -> Call<'a> {
    Call {
        origin: Some(origin),
        ..Call::new(Method::PATCH, NETWORK, creds).json(body)
    }
}

#[tokio::test]
async fn it_network_settings_view_lock_and_validation() {
    let root = TempDir::new().unwrap();
    let clock = TestClock::new(START);
    let stack = Stack::start(root.path(), &clock).await;
    let (admin, _) = stack.settings_admin().await;

    let view = stack.read_settings("network", &admin).await;
    assert_eq!(
        view,
        json!({
            "publicUrl": null,
            "allowedIps": [],
            "allowedIpsLocked": false,
            "lanHostnames": [],
            "publicUrlLocked": true,
            "effectivePublicUrl": "https://files.example.test",
            // PALMYRA_TRUST_PROXY defaults to automatic mode.
            "trustProxyConfigured": true,
        })
    );

    // `PALMYRA_BASE_URL` decides the public address: the setting is refused.
    let before = stack.all_stored_settings().await;
    let locked = stack
        .patch_settings(
            "network",
            &admin,
            &json!({ "publicUrl": "https://other.example.test" }),
        )
        .await;
    assert_code(&locked, StatusCode::CONFLICT, "PUBLIC_URL_LOCKED");
    assert_eq!(stack.all_stored_settings().await, before);
    assert!(stack.public_url_audit().await.is_empty());

    let patched = stack
        .patch_ok(
            "network",
            &admin,
            &json!({ "lanHostnames": ["NAS.Lan.", "palmyra.home", "nas.lan"] }),
        )
        .await;
    assert_eq!(patched["lanHostnames"], json!(["nas.lan", "palmyra.home"]));
    assert_eq!(
        stack.stored_setting("lan_hostnames").await.unwrap().0,
        r#"["nas.lan","palmyra.home"]"#
    );

    let too_many: Vec<String> = (0..11).map(|index| format!("host{index}.lan")).collect();
    for body in [
        json!({ "lanHostnames": ["192.168.1.10"] }),
        json!({ "lanHostnames": ["[fd00::1]"] }),
        json!({ "lanHostnames": ["bad_name.lan"] }),
        json!({ "lanHostnames": ["nas.lan:8080"] }),
        json!({ "lanHostnames": ["files.example.test"] }),
        json!({ "lanHostnames": [""] }),
        json!({ "lanHostnames": "nas.lan" }),
        json!({ "lanHostnames": too_many }),
        json!({ "allowedIps": "192.168.1.0/24" }),
        json!({ "allowedIps": ["192.168.1.0/33"] }),
        json!({ "trustProxyConfigured": true }),
        json!({ "effectivePublicUrl": "https://evil.example" }),
    ] {
        let before = stack.all_stored_settings().await;
        let rejected = stack.patch_settings("network", &admin, &body).await;
        assert_eq!(
            rejected.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{body} {}",
            rejected.text()
        );
        assert_eq!(stack.all_stored_settings().await, before, "{body}");
    }

    // Every network change needs recent authentication.
    clock.advance(Duration::from_secs(6 * 60));
    let stale = stack
        .patch_settings(
            "network",
            &admin,
            &json!({ "allowedIps": ["192.168.1.0/24"] }),
        )
        .await;
    assert_code(&stale, StatusCode::FORBIDDEN, "AUTH_RECENT_AUTH_REQUIRED");
    assert!(stack.settings.current().general.allowed_ips.is_empty());
    stack.stop().await;
}

#[tokio::test]
async fn it_public_url_change_is_validated_audited_and_live() {
    let root = TempDir::new().unwrap();
    let clock = TestClock::new(START);
    let stack = Stack::start_unlocked(root.path(), &clock).await;
    // Unknown hosts are refused (421) only once setup is done.
    stack.complete_setup().await;
    let (admin, admin_id) = stack.settings_admin().await;

    let view = stack.read_settings("network", &admin).await;
    assert_eq!(view["publicUrl"], "https://files.example.test");
    assert_eq!(view["publicUrlLocked"], false);
    assert_eq!(view["effectivePublicUrl"], "https://files.example.test");

    for invalid in [
        "http://share.example.test",
        "https://share.example.test/palmyra",
        "https://share.example.test/?a=1",
        "https://share.example.test/#top",
        "https://user@share.example.test",
        "ftp://share.example.test",
        "share.example.test",
        "https://share_example.test",
        "https://share.example.test\\",
        " https://share.example.test",
        "javascript:alert(1)",
    ] {
        let rejected = stack
            .patch_settings("network", &admin, &json!({ "publicUrl": invalid }))
            .await;
        assert_eq!(
            rejected.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{invalid}: {}",
            rejected.text()
        );
        assert_eq!(rejected.error_code(), "SETTING_VALUE_INVALID", "{invalid}");
    }
    let clash = stack
        .patch_settings(
            "network",
            &admin,
            &json!({ "publicUrl": "https://nas.lan", "lanHostnames": ["nas.lan"] }),
        )
        .await;
    assert_code(
        &clash,
        StatusCode::UNPROCESSABLE_ENTITY,
        "SETTING_VALUE_INVALID",
    );
    assert!(stack.public_url_audit().await.is_empty());

    // A stale session cannot move the public address.
    clock.advance(Duration::from_secs(6 * 60));
    let stale = stack
        .patch_settings("network", &admin, &json!({ "publicUrl": SHARE_ORIGIN }))
        .await;
    assert_code(&stale, StatusCode::FORBIDDEN, "AUTH_RECENT_AUTH_REQUIRED");
    let reauth = stack.reauth_with_password(&admin, 10).await;
    assert_eq!(reauth.status, StatusCode::NO_CONTENT, "{}", reauth.text());

    let changed = stack
        .call(
            network_patch(
                &admin,
                &json!({ "publicUrl": "HTTPS://Share.Example.TEST.:443/" }),
                BASE_URL,
            ),
            10,
        )
        .await;
    assert_eq!(changed.status, StatusCode::OK, "{}", changed.text());
    assert_eq!(changed.json()["publicUrl"], SHARE_ORIGIN);
    assert_eq!(changed.json()["effectivePublicUrl"], SHARE_ORIGIN);
    assert_eq!(
        stack.stored_setting("public_url").await.unwrap().0,
        format!("\"{SHARE_ORIGIN}\"")
    );
    let audit = stack.public_url_audit().await;
    assert_eq!(audit.len(), 1, "{audit:?}");
    assert_eq!(audit[0].0, "user");
    assert_eq!(audit[0].1.as_deref(), Some(admin_id.as_str()));
    assert_eq!(audit[0].3.as_deref(), Some("public_url"));
    let metadata: Value = serde_json::from_str(&audit[0].4).unwrap();
    assert_eq!(metadata["from"], BASE_URL);
    assert_eq!(metadata["to"], SHARE_ORIGIN);

    // Without a restart: the old address is now unknown, the new one public.
    let old = stack
        .anonymous_at(Method::GET, BOOTSTRAP, "files.example.test", None)
        .await;
    assert_code(&old, StatusCode::MISDIRECTED_REQUEST, "HOST_NOT_ALLOWED");
    let new = stack
        .anonymous_at(Method::GET, BOOTSTRAP, SHARE_HOST, None)
        .await;
    assert_eq!(new.status, StatusCode::OK, "{}", new.text());
    assert_eq!(new.json()["publicUrl"], SHARE_ORIGIN);
    assert_eq!(new.json()["accessScope"], "public");
    let local = stack
        .anonymous_at(Method::GET, BOOTSTRAP, LAN_HOST, None)
        .await;
    assert_eq!(local.json()["accessScope"], "local");
    assert_eq!(local.json()["publicUrl"], SHARE_ORIGIN);

    // The session keeps working from the new address and from the LAN.
    let read = stack
        .at(
            Call {
                origin: Some(SHARE_ORIGIN),
                ..Call::new(Method::GET, NETWORK, &admin)
            },
            SHARE_HOST,
        )
        .await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.text());

    // Cleared: the setting is removed and the operator default takes over.
    let cleared = stack
        .at(
            network_patch(&admin, &json!({ "publicUrl": null }), LAN_ORIGIN),
            LAN_HOST,
        )
        .await;
    assert_eq!(cleared.status, StatusCode::OK, "{}", cleared.text());
    assert_eq!(cleared.json()["publicUrl"], Value::Null);
    assert_eq!(
        cleared.json()["effectivePublicUrl"],
        "http://localhost:5487"
    );
    assert_eq!(stack.public_url_audit().await.len(), 2);
    let gone = stack
        .anonymous_at(Method::GET, BOOTSTRAP, SHARE_HOST, None)
        .await;
    assert_code(&gone, StatusCode::MISDIRECTED_REQUEST, "HOST_NOT_ALLOWED");

    // Allowing only another network from the LAN locks the LAN out; loopback stays.
    let off = stack
        .at(
            network_patch(
                &admin,
                &json!({ "allowedIps": ["100.100.53.1/24"] }),
                LAN_ORIGIN,
            ),
            LAN_HOST,
        )
        .await;
    assert_eq!(off.status, StatusCode::OK, "{}", off.text());
    let refused = stack
        .anonymous_at(Method::GET, BOOTSTRAP, LAN_HOST, None)
        .await;
    assert_code(
        &refused,
        StatusCode::MISDIRECTED_REQUEST,
        "HOST_NOT_ALLOWED",
    );
    let loopback = stack
        .anonymous_at(Method::GET, BOOTSTRAP, "127.0.0.1:5487", None)
        .await;
    assert_eq!(loopback.status, StatusCode::OK, "{}", loopback.text());
    stack.stop().await;
}

#[tokio::test]
async fn it_single_sign_on_is_hidden_and_refused_on_local_addresses() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let admin = stack.operator(60).await;
    let idp = FakeIdp::start().await;
    idp.serve_healthy_oidc();
    let mut body = oidc_body(&idp, "corp");
    body["enabled"] = json!(true);
    stack.created(&admin, &body).await;

    let public = stack.get(BOOTSTRAP, None, 10).await;
    assert_eq!(public.json()["accessScope"], "public");
    assert_eq!(public.json()["publicUrl"], BASE_URL);
    assert_eq!(public.json()["providers"].as_array().unwrap().len(), 1);
    let listed = stack.get(PROVIDERS, None, 10).await;
    assert_eq!(listed.json()["providers"].as_array().unwrap().len(), 1);

    for host in [LAN_HOST, "localhost:5487", "[::1]:5487"] {
        let bootstrap = stack.anonymous_at(Method::GET, BOOTSTRAP, host, None).await;
        assert_eq!(
            bootstrap.status,
            StatusCode::OK,
            "{host}: {}",
            bootstrap.text()
        );
        assert_eq!(bootstrap.json()["accessScope"], "local", "{host}");
        assert_eq!(bootstrap.json()["publicUrl"], BASE_URL, "{host}");
        assert_eq!(bootstrap.json()["providers"], json!([]), "{host}");
        assert_eq!(bootstrap.json()["passwordLoginEnabled"], true, "{host}");

        let list = stack.anonymous_at(Method::GET, PROVIDERS, host, None).await;
        assert_eq!(list.status, StatusCode::OK, "{host}");
        assert_eq!(list.json(), json!({ "providers": [] }), "{host}");
    }

    let before = stack
        .scalar_i64("SELECT COUNT(*) FROM oauth_auth_requests")
        .await;
    let authorize = stack
        .anonymous_at(
            Method::POST,
            &format!("{PROVIDERS}/corp/authorize"),
            LAN_HOST,
            Some(&json!({ "purpose": "login" })),
        )
        .await;
    assert_code(
        &authorize,
        StatusCode::FORBIDDEN,
        "PROVIDER_PUBLIC_URL_ONLY",
    );
    assert!(authorize.set_cookies().is_empty());
    assert_eq!(
        stack
            .scalar_i64("SELECT COUNT(*) FROM oauth_auth_requests")
            .await,
        before
    );

    let callback = stack
        .anonymous_at(
            Method::GET,
            &format!("{PROVIDERS}/corp/callback?code=abc&state=def"),
            LAN_HOST,
            None,
        )
        .await;
    assert_code(&callback, StatusCode::FORBIDDEN, "PROVIDER_PUBLIC_URL_ONLY");
    assert!(callback.set_cookies().is_empty());

    let link = stack
        .at(
            Call {
                origin: Some(LAN_ORIGIN),
                ..Call::new(Method::POST, "/api/v1/auth/providers/corp/link", &admin)
            },
            LAN_HOST,
        )
        .await;
    assert_code(&link, StatusCode::FORBIDDEN, "PROVIDER_PUBLIC_URL_ONLY");

    // The public address still starts the flow, with the public callback.
    let started = stack
        .post_json(
            &format!("{PROVIDERS}/corp/authorize"),
            &json!({ "purpose": "login" }).to_string(),
            11,
            None,
        )
        .await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.text());
    assert!(started.json()["authorizationUrl"]
        .as_str()
        .unwrap()
        .contains("files.example.test%2Fapi%2Fv1%2Fauth%2Fproviders%2Fcorp%2Fcallback"));
    stack.stop().await;
}

#[tokio::test]
async fn it_single_sign_on_runs_everywhere_without_a_public_url() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start_unlocked(root.path(), &TestClock::new(START)).await;
    let admin = stack.operator(60).await;
    let idp = FakeIdp::start().await;
    idp.serve_healthy_oidc();
    let mut body = oidc_body(&idp, "corp");
    body["enabled"] = json!(true);
    stack.created(&admin, &body).await;
    stack.store_public_url(None).await;

    let bootstrap = stack
        .anonymous_at(Method::GET, BOOTSTRAP, LAN_HOST, None)
        .await;
    assert_eq!(bootstrap.json()["publicUrl"], Value::Null);
    assert_eq!(bootstrap.json()["accessScope"], "local");
    assert_eq!(bootstrap.json()["providers"].as_array().unwrap().len(), 1);
    stack.stop().await;
}

#[tokio::test]
async fn it_lan_invite_links_and_mail_use_the_public_url() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start_unlocked(root.path(), &TestClock::new(START)).await;
    stack.enable_smtp().await;
    let (admin, _) = stack.settings_admin().await;
    assert!(stack.settings.current().general.allowed_ips.is_empty());

    let body = json!({ "email": "guest@example.test", "role": "user", "sendEmail": true });
    let created = stack
        .at(
            Call {
                origin: Some(LAN_ORIGIN),
                ..Call::new(Method::POST, INVITES, &admin).json(&body)
            },
            LAN_HOST,
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text());
    let url = created.json()["inviteUrl"].as_str().unwrap().to_owned();
    assert!(url.starts_with(&format!("{BASE_URL}/invite/")), "{url}");
    assert!(!url.contains(LAN_ADDRESS), "{url}");

    stack.deliver_mail().await;
    let captured = stack.mail.captured();
    assert_eq!(captured.len(), 1);
    let message = &captured[0].message;
    assert!(message.text.contains(&url), "{}", message.text);
    for text in [&message.text, &message.html, &message.subject] {
        assert!(!text.contains(LAN_ADDRESS), "{text}");
    }
    stack.stop().await;
}

#[tokio::test]
async fn it_lan_password_reset_mail_links_to_the_public_url() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start_unlocked(root.path(), &TestClock::new(START)).await;
    stack.enable_smtp().await;
    let hash = password_hash();
    stack
        .user(UserSpec::local("ada", "ada@example.test", &hash))
        .await;

    let requested = stack
        .anonymous_at(
            Method::POST,
            FORGOT,
            LAN_HOST,
            Some(&json!({ "identifier": "ada@example.test" })),
        )
        .await;
    assert_eq!(
        requested.status,
        StatusCode::ACCEPTED,
        "{}",
        requested.text()
    );

    stack.deliver_mail().await;
    let captured = stack.mail.captured();
    assert_eq!(captured.len(), 1);
    let message = &captured[0].message;
    let prefix = format!("{BASE_URL}/reset-password/");
    assert!(message.text.contains(&prefix), "{}", message.text);
    let html = message.html.replace("&#x2f;", "/").replace("&#47;", "/");
    assert!(html.contains(&prefix), "{html}");
    for text in [&message.text, &message.html, &message.subject] {
        assert!(!text.contains(LAN_ADDRESS), "{text}");
    }
    stack.stop().await;
}

#[tokio::test]
async fn it_lan_tus_location_is_on_the_public_url() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start_unlocked(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let planned = stack.planned(&alice, "a.bin", Some(10)).await;

    let created = stack
        .tus_send(
            stack
                .create_req(&alice, &planned, Some(10))
                .origin(LAN_ORIGIN)
                .header("host", LAN_HOST),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text());
    // Absolute, and on the public address even though the request came in
    // over the LAN.
    let location = header(&created, "location");
    let id = upload_id_of(&created);
    assert_eq!(location, format!("{BASE_URL}/api/v1/uploads/tus/{id}"));
    assert!(!location.contains(LAN_ADDRESS), "{location}");
    stack.stop().await;
}

#[tokio::test]
async fn it_cli_reset_network_clears_the_public_url_and_is_audited() {
    let root = TempDir::new().unwrap();
    let clock = TestClock::new(START);
    let stack = Stack::start_unlocked(root.path(), &clock).await;
    let config = OperatorConfig::load(&EnvironmentSource::from_vars([(
        "PALMYRA_DATA_DIR",
        root.path().to_str().unwrap(),
    )]))
    .unwrap()
    .config;

    stack.stop().await;

    // Refused while a server holds the data directory.
    let data_dir = DataDir::prepare(root.path(), None).unwrap();
    let (server, _) = InstanceLock::acquire(data_dir.root(), &clock).unwrap();
    let mut out = Vec::new();
    let busy = reset_network(&config, Arc::new(clock.clone()), &mut out).await;
    assert!(
        matches!(
            busy,
            Err(CliError::DataDirInUse {
                allows_concurrent: false,
                ..
            })
        ),
        "{busy:?}"
    );
    assert!(out.is_empty());
    server.release().unwrap();

    let stack = Stack::start_configured(
        root.path(),
        &clock,
        Routes::new(),
        &[("PALMYRA_BASE_URL", "")],
    )
    .await;
    assert_eq!(
        stack.stored_setting("public_url").await.unwrap().0,
        format!("\"{BASE_URL}\"")
    );
    stack.stop().await;

    let mut out = Vec::new();
    let reset = reset_network(&config, Arc::new(clock.clone()), &mut out)
        .await
        .unwrap();
    assert_eq!(reset.previous_public_url.as_deref(), Some(BASE_URL));
    assert_eq!(reset.effective, "http://localhost:5487");
    assert!(!reset.locked);
    let printed = String::from_utf8(out).unwrap();
    assert!(printed.contains("http://localhost:5487"), "{printed}");
    assert!(printed.contains(BASE_URL), "{printed}");

    let stack = Stack::start_configured(
        root.path(),
        &clock,
        Routes::new(),
        &[("PALMYRA_BASE_URL", "")],
    )
    .await;
    assert!(stack.stored_setting("public_url").await.is_none());
    assert_eq!(stack.settings.current().general.public_url, None);
    let audit = stack.public_url_audit().await;
    assert_eq!(audit.len(), 1, "{audit:?}");
    assert_eq!(audit[0].0, "operator_cli");
    assert_eq!(audit[0].1, None);
    assert_eq!(audit[0].2.as_deref(), Some(NETWORK_RESET_ACTOR));
    let metadata: Value = serde_json::from_str(&audit[0].4).unwrap();
    assert_eq!(metadata["from"], BASE_URL);
    assert_eq!(metadata["to"], Value::Null);
    stack.stop().await;

    // Idempotent, and it says so.
    let mut out = Vec::new();
    let again = reset_network(&config, Arc::new(clock.clone()), &mut out)
        .await
        .unwrap();
    assert!(!again.changed());
    assert!(String::from_utf8(out)
        .unwrap()
        .contains("already at their defaults"));
}
