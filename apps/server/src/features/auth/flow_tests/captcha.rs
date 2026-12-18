//! The bot check end to end: saving and testing the keys, the forms that ask
//! for it, the local network rule, and the way back in from the host.

use super::profile::assert_code;
use super::*;
use crate::cli::admin::{disable_captcha, CAPTCHA_OFF_ACTOR};
use crate::config::{EnvironmentSource, OperatorConfig};
use crate::features::captcha::tests::{BAD_SECRET, GOOD_TOKEN};
use crate::features::captcha::{CaptchaCheck, CAPTCHA_TOKEN};

const CHECK: &str = "captcha/check";
const SECRET: &str = "captcha-secret-sentinel-71c0";

fn keys(provider: &str, secret: &str) -> Value {
    json!({ "provider": provider, "siteKey": "site-key_1", "secretKey": secret })
}

impl Stack {
    async fn captcha_post(&self, path: &str, body: &Value, answer: Option<&str>) -> Fetched {
        let mut builder = Request::builder()
            .method(Method::POST)
            .uri(path)
            .header(CONTENT_TYPE, "application/json")
            .header(ORIGIN, BASE_URL);
        if let Some(answer) = answer {
            builder = builder.header(CAPTCHA_TOKEN, answer);
        }
        self.send(with_peer(
            builder.body(Body::from(body.to_string())).unwrap(),
            60,
        ))
        .await
    }

    async fn prove(&self, admin: &Credentials, answer: &str) -> Fetched {
        let request = Request::builder()
            .method(Method::POST)
            .uri(format!("{}/{CHECK}", super::admin_settings::SETTINGS))
            .header(ORIGIN, BASE_URL)
            .header(
                COOKIE,
                format!(
                    "palmyra_session={}; palmyra_csrf={}",
                    admin.session, admin.csrf
                ),
            )
            .header(CSRF_HEADER, &admin.csrf)
            .header(CAPTCHA_TOKEN, answer)
            .body(Body::empty())
            .unwrap();
        self.send(with_peer(request, 10)).await
    }

    async fn captcha_on(&self, admin: &Credentials) {
        self.patch_ok("captcha", admin, &keys("turnstile", SECRET))
            .await;
        let proven = self.prove(admin, GOOD_TOKEN).await;
        assert_eq!(proven.status, StatusCode::OK, "{}", proven.text());
        assert_eq!(proven.json()["active"], true);
    }
}

#[tokio::test]
async fn it_captcha_keys_count_only_after_a_passed_check() {
    let root = TempDir::new().unwrap();
    let clock = TestClock::new(START);
    let stack = Stack::start(root.path(), &clock).await;
    let (admin, _) = stack.settings_admin().await;
    let credentials = json!({ "identifier": "root", "password": PASSWORD });

    for (body, missing) in [
        (json!({ "provider": "turnstile" }), "siteKey"),
        (
            json!({ "provider": "recaptcha", "siteKey": "abc" }),
            "secretKey",
        ),
    ] {
        let refused = stack
            .settings_call(Method::PATCH, Some("captcha"), &admin, Some(&body), 10)
            .await;
        assert_code(
            &refused,
            StatusCode::UNPROCESSABLE_ENTITY,
            "SETTING_VALUE_INVALID",
        );
        assert_eq!(refused.json()["error"]["details"]["key"], missing);
    }

    let saved = stack
        .patch_ok("captcha", &admin, &keys("turnstile", SECRET))
        .await;
    assert_eq!(saved["secretKeyConfigured"], true);
    assert_eq!(saved["active"], false);
    assert!(!saved.to_string().contains(SECRET));

    // Saved but untested: nothing is asked yet.
    let open = stack.captcha_post(LOGIN, &credentials, None).await;
    assert_eq!(open.status, StatusCode::OK, "{}", open.text());

    let refused = stack.prove(&admin, "a-bot").await;
    assert_code(&refused, StatusCode::FORBIDDEN, "CAPTCHA_FAILED");
    stack.captcha_on(&admin).await;

    for answer in [None, Some("a-bot")] {
        let refused = stack.captcha_post(LOGIN, &credentials, answer).await;
        assert_code(&refused, StatusCode::FORBIDDEN, "CAPTCHA_FAILED");
        assert!(refused.set_cookies().is_empty());
    }
    let passed = stack
        .captcha_post(LOGIN, &credentials, Some(GOOD_TOKEN))
        .await;
    assert_eq!(passed.status, StatusCode::OK, "{}", passed.text());

    // New keys have to prove themselves again, and wrong ones never do.
    let changed = stack
        .patch_ok("captcha", &admin, &json!({ "secretKey": BAD_SECRET }))
        .await;
    assert_eq!(changed["active"], false);
    let refused = stack.prove(&admin, GOOD_TOKEN).await;
    assert_code(
        &refused,
        StatusCode::UNPROCESSABLE_ENTITY,
        "SETTING_VALUE_INVALID",
    );
    let open = stack.captcha_post(LOGIN, &credentials, None).await;
    assert_eq!(open.status, StatusCode::OK, "{}", open.text());

    for event in stack.settings_audit().await {
        assert!(!format!("{event:?}").contains(SECRET));
    }
    stack.stop().await;
}

#[tokio::test]
async fn it_captcha_asks_only_the_chosen_forms() {
    let root = TempDir::new().unwrap();
    let clock = TestClock::new(START);
    let stack = Stack::start(root.path(), &clock).await;
    let (admin, _) = stack.settings_admin().await;
    stack.captcha_on(&admin).await;
    let forgot = "/api/v1/auth/password/forgot";
    let receive = "/api/v1/public/reverse-shares/no-such-link/sessions";
    let share = "/api/v1/public/shares/no-such-share/authorize";
    let identifier = json!({ "identifier": "root" });
    let password = json!({ "password": "guess" });

    for (path, body) in [(forgot, &identifier), (receive, &json!({}))] {
        let refused = stack.captcha_post(path, body, None).await;
        assert_code(&refused, StatusCode::FORBIDDEN, "CAPTCHA_FAILED");
    }
    // Share passwords are not asked by default.
    let unasked = stack.captcha_post(share, &password, None).await;
    assert_eq!(unasked.status, StatusCode::NOT_FOUND, "{}", unasked.text());

    stack
        .patch_ok(
            "captcha",
            &admin,
            &json!({ "passwordReset": false, "receive": false, "sharePassword": true }),
        )
        .await;
    for (path, body) in [(forgot, &identifier), (receive, &json!({}))] {
        let unasked = stack.captcha_post(path, body, None).await;
        assert_ne!(unasked.status, StatusCode::FORBIDDEN, "{}", unasked.text());
    }
    let refused = stack.captcha_post(share, &password, None).await;
    assert_code(&refused, StatusCode::FORBIDDEN, "CAPTCHA_FAILED");
    // A share without a password has no form to protect.
    let open = stack.captcha_post(share, &json!({}), None).await;
    assert_eq!(open.status, StatusCode::NOT_FOUND, "{}", open.text());
    stack.stop().await;
}

#[tokio::test]
async fn it_captcha_needs_a_public_domain() {
    let root = TempDir::new().unwrap();
    let clock = TestClock::new(START);
    for (address, usable) in [
        ("http://192.168.1.20:8080", false),
        ("http://palmyra.lan", false),
        (BASE_URL, true),
    ] {
        let stack = Stack::start_configured(
            root.path(),
            &clock,
            Routes::new(),
            &[("PALMYRA_BASE_URL", address)],
        )
        .await;
        let found = stack.address.public_domain();
        assert_eq!(found.is_some(), usable, "{address}");
        stack.stop().await;
    }
}

#[test]
fn unit_captcha_answer_is_read_from_its_header() {
    let request = Request::builder()
        .header(CAPTCHA_TOKEN, "x".repeat(9000))
        .body(Body::empty())
        .unwrap();
    // Too long to be an answer: the same as none.
    assert!(format!("{:?}", CaptchaCheck::of(&request)).contains("token: None"));
}

#[tokio::test]
async fn it_cli_disable_captcha_opens_the_forms_and_is_audited() {
    let root = TempDir::new().unwrap();
    let clock = TestClock::new(START);
    let stack = Stack::start(root.path(), &clock).await;
    let (admin, _) = stack.settings_admin().await;
    stack.captcha_on(&admin).await;
    stack.stop().await;

    let config = OperatorConfig::load(&EnvironmentSource::from_vars([(
        "PALMYRA_DATA_DIR",
        root.path().to_str().unwrap(),
    )]))
    .unwrap()
    .config;
    let mut out = Vec::new();
    assert!(disable_captcha(&config, Arc::new(clock.clone()), &mut out)
        .await
        .unwrap());
    assert!(!disable_captcha(&config, Arc::new(clock.clone()), &mut out)
        .await
        .unwrap());

    let stack = Stack::start(root.path(), &clock).await;
    let captcha = stack.settings.current().captcha.clone();
    assert!(captcha.active().is_none());
    assert_eq!(captcha.site_key.as_deref(), Some("site-key_1"));
    let open = stack.login("root", PASSWORD, 61).await;
    assert_eq!(open.status, StatusCode::OK, "{}", open.text());
    let labels: Vec<(String,)> =
        sqlx::query_as("SELECT actor_label FROM audit_events WHERE actor_type = 'operator_cli'")
            .fetch_all(stack.pools.reader().executor())
            .await
            .unwrap();
    assert_eq!(labels, [(CAPTCHA_OFF_ACTOR.to_owned(),)]);
    stack.stop().await;
}
