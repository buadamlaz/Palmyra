use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::response::{IntoResponse, Response};
use http::header::{HOST, SET_COOKIE, STRICT_TRANSPORT_SECURITY};
use http::{HeaderMap, HeaderValue, Method, StatusCode, Uri};
use http_body_util::{BodyExt, Limited};
use rstest::rstest;
use serde_json::Value;
use time::macros::datetime;
use tower::{Service, ServiceExt};
use url::Url;
use utoipa_axum::routes;

use super::{classify, parse_authority, request_authority, AccessScope, Authority, RequestScope};
use crate::app::auth_class::AuthClass;
use crate::app::router::{
    with_middleware, HttpEdge, RateLimitClass, RoutePolicy, Routes, Transport,
};
use crate::config::{EnvironmentSource, OperatorConfig};
use crate::domain::clock::TestClock;
use crate::features::settings::address::AddressSnapshot;
use crate::features::settings::model::AppSettings;
use crate::features::settings::{PublicAddress, SettingsHandle};
use crate::infra::crypto::token::Token;
use crate::infra::http::cookies::{browser, CookiePolicy, CSRF_COOKIE};
use crate::infra::http::csrf::{CsrfGuard, CSRF_HEADER};
use crate::infra::http::headers::SecurityHeaders;
use crate::infra::http::proxy::TrustedProxies;

const PUBLIC: &str = "https://files.example.com";
/// No allowed addresses listed: every IP literal may open the instance.
const ANY: &[&str] = &[];
/// Only a Tailscale network is listed.
const TAILNET: &[&str] = &["100.100.53.0/24"];

fn snapshot(public: Option<&str>, allowed: &[&str], names: &[&str]) -> AddressSnapshot {
    let configured = public.map(|text| Url::parse(text).unwrap());
    AddressSnapshot {
        effective: configured
            .clone()
            .unwrap_or_else(|| Url::parse("http://localhost:5487").unwrap()),
        configured,
        allowed_ips: allowed
            .iter()
            .map(|network| network.parse().unwrap())
            .collect(),
        lan_hostnames: names.iter().map(|name| (*name).to_owned()).collect(),
        setup_completed: true,
    }
}

fn scope_of(host: &str, address: &AddressSnapshot) -> AccessScope {
    classify(parse_authority(host).as_ref(), address, false).access()
}

#[rstest]
#[case::public("files.example.com", AccessScope::Public)]
#[case::public_upper("FILES.Example.COM", AccessScope::Public)]
#[case::public_trailing_dot("files.example.com.", AccessScope::Public)]
#[case::public_default_port("files.example.com:443", AccessScope::Public)]
#[case::public_other_port("files.example.com:8443", AccessScope::Unknown)]
#[case::public_plain_port("files.example.com:80", AccessScope::Unknown)]
#[case::private_v4("192.168.1.50:5487", AccessScope::Local)]
#[case::private_v4_no_port("192.168.1.50", AccessScope::Local)]
#[case::private_ten("10.0.0.2:5487", AccessScope::Local)]
#[case::private_172("172.20.1.1:5487", AccessScope::Local)]
#[case::link_local("169.254.10.10:5487", AccessScope::Local)]
#[case::ula("[fd00::1]:5487", AccessScope::Local)]
#[case::ula_no_port("[fd00::1]", AccessScope::Local)]
#[case::ipv6_link_local("[fe80::1]:5487", AccessScope::Local)]
#[case::mapped_private("[::ffff:192.168.1.50]:5487", AccessScope::Local)]
#[case::loopback("127.0.0.1:5487", AccessScope::Local)]
#[case::loopback_v6("[::1]:5487", AccessScope::Local)]
#[case::localhost("localhost:5487", AccessScope::Local)]
#[case::localhost_upper("LOCALHOST", AccessScope::Local)]
#[case::extra_name("palmyra.lan:5487", AccessScope::Local)]
#[case::extra_name_dot("Palmyra.LAN.:5487", AccessScope::Local)]
#[case::public_ip("203.0.113.9:5487", AccessScope::Local)]
#[case::tailscale("100.100.53.10:3400", AccessScope::Local)]
#[case::global_v6("[2001:db8::1]:5487", AccessScope::Local)]
#[case::unspecified("0.0.0.0:5487", AccessScope::Local)]
#[case::other_name("nas.lan:5487", AccessScope::Unknown)]
#[case::rebinding("attacker.example", AccessScope::Unknown)]
#[case::rebinding_port("attacker.example:5487", AccessScope::Unknown)]
#[case::subdomain("evil.files.example.com", AccessScope::Unknown)]
#[case::suffix("files.example.com.evil", AccessScope::Unknown)]
#[case::localhost_suffix("localhost.attacker.example", AccessScope::Unknown)]
#[case::decimal_ip("3232235826", AccessScope::Unknown)]
#[case::hex_ip("0xc0a80132", AccessScope::Unknown)]
fn unit_host_decides_the_scope(#[case] host: &str, #[case] expected: AccessScope) {
    let address = snapshot(Some(PUBLIC), ANY, &["palmyra.lan"]);
    assert_eq!(scope_of(host, &address), expected, "{host}");
}

#[rstest]
#[case::empty("")]
#[case::userinfo("user@files.example.com")]
#[case::path("files.example.com/x")]
#[case::empty_port("files.example.com:")]
#[case::zero_port("files.example.com:0")]
#[case::big_port("files.example.com:65536")]
#[case::two_colons("files.example.com:1:2")]
#[case::bare_v6("fd00::1")]
#[case::unclosed("[fd00::1")]
#[case::zone("[fe80::1%25eth0]")]
#[case::space("files.example.com ")]
#[case::empty_label("files..example.com")]
#[case::underscore("my_nas.lan")]
#[case::percent("files%2eexample.com")]
fn unit_malformed_authority_is_unknown(#[case] host: &str) {
    assert_eq!(parse_authority(host), None, "{host:?}");
    let address = snapshot(Some(PUBLIC), ANY, &[]);
    assert_eq!(
        classify(parse_authority(host).as_ref(), &address, false).access(),
        AccessScope::Unknown
    );
}

#[test]
fn unit_allowed_ips_limit_ip_literals_but_not_names() {
    let address = snapshot(Some(PUBLIC), TAILNET, &["palmyra.lan"]);
    for host in [
        "localhost:5487",
        "127.0.0.1:5487",
        "[::1]:5487",
        "100.100.53.10:3400",
        "[::ffff:100.100.53.10]:3400",
        "palmyra.lan:5487",
    ] {
        assert_eq!(scope_of(host, &address), AccessScope::Local, "{host}");
    }
    for host in [
        "192.168.1.50:5487",
        "[fd00::1]:5487",
        "100.100.54.1:3400",
        "203.0.113.9:5487",
        "nas.lan:5487",
    ] {
        assert_eq!(scope_of(host, &address), AccessScope::Unknown, "{host}");
    }
    assert_eq!(scope_of("files.example.com", &address), AccessScope::Public);
}

#[test]
fn unit_without_a_public_url_the_default_host_is_public() {
    let address = snapshot(None, ANY, &[]);
    let scope = classify(parse_authority("localhost:5487").as_ref(), &address, false);
    assert_eq!(scope.access(), AccessScope::Public);
    assert_eq!(scope.public_url(), None);
    assert!(scope.single_sign_on_allowed());
    assert!(!scope.secure());
    assert!(!scope.hsts());
    let lan = classify(
        parse_authority("192.168.1.50:5487").as_ref(),
        &address,
        false,
    );
    assert_eq!(lan.access(), AccessScope::Local);
    assert!(lan.single_sign_on_allowed());
    assert_eq!(
        scope_of("files.example.com", &address),
        AccessScope::Unknown
    );
}

#[test]
fn unit_public_ip_and_port_origin_match_exactly() {
    // Only listed addresses: the public IP on another port is not local either.
    let address = snapshot(Some("https://[2001:db8::1]:8443"), TAILNET, &[]);
    assert_eq!(
        scope_of("[2001:db8::1]:8443", &address),
        AccessScope::Public
    );
    assert_eq!(scope_of("[2001:db8::1]", &address), AccessScope::Unknown);
    let address = snapshot(Some("http://localhost:5487"), ANY, &[]);
    assert_eq!(scope_of("localhost:5487", &address), AccessScope::Public);
    assert_eq!(scope_of("localhost:8080", &address), AccessScope::Local);
}

#[rstest]
#[case::public_https("files.example.com", false, true, true)]
#[case::public_https_forwarded("files.example.com", true, true, true)]
#[case::lan_plain("192.168.1.50:5487", false, false, false)]
#[case::lan_forwarded_https("192.168.1.50:5487", true, true, false)]
#[case::loopback("localhost:5487", false, false, false)]
fn unit_secure_cookies_and_hsts_follow_the_scope(
    #[case] host: &str,
    #[case] forwarded_https: bool,
    #[case] secure: bool,
    #[case] hsts: bool,
) {
    let address = snapshot(Some(PUBLIC), ANY, &[]);
    let scope = classify(parse_authority(host).as_ref(), &address, forwarded_https);
    assert_eq!(scope.secure(), secure, "{host}");
    assert_eq!(scope.hsts(), hsts, "{host}");
}

#[test]
fn unit_http_public_address_is_never_secure_unless_forwarded() {
    let address = snapshot(Some("http://localhost:5487"), ANY, &[]);
    let plain = classify(parse_authority("localhost:5487").as_ref(), &address, false);
    assert!(!plain.secure());
    assert!(!plain.hsts());
    let forwarded = classify(parse_authority("localhost:5487").as_ref(), &address, true);
    assert!(forwarded.secure());
    assert!(!forwarded.hsts());
}

#[test]
fn unit_single_sign_on_runs_only_on_the_public_address() {
    let address = snapshot(Some(PUBLIC), ANY, &["palmyra.lan"]);
    let public = classify(
        parse_authority("files.example.com").as_ref(),
        &address,
        false,
    );
    assert!(public.single_sign_on_allowed());
    for host in ["192.168.1.50:5487", "localhost:5487", "palmyra.lan"] {
        let scope = classify(parse_authority(host).as_ref(), &address, false);
        assert!(!scope.single_sign_on_allowed(), "{host}");
        assert_eq!(
            scope.public_url_text().as_deref(),
            Some("https://files.example.com")
        );
    }
}

fn authority(uri: &str, hosts: &[&str]) -> Option<Authority> {
    let mut headers = HeaderMap::new();
    for host in hosts {
        headers.append(HOST, HeaderValue::from_str(host).unwrap());
    }
    request_authority(&uri.parse::<Uri>().unwrap(), &headers)
}

#[test]
fn unit_request_authority_fails_closed_on_ambiguity() {
    assert!(authority("/x", &["files.example.com"]).is_some());
    assert!(authority("/x", &[]).is_none());
    assert!(authority("/x", &["files.example.com", "files.example.com"]).is_none());
    assert!(authority("http://files.example.com/x", &[]).is_some());
    assert!(authority("http://files.example.com/x", &["FILES.example.com"]).is_some());
    assert!(authority("http://files.example.com/x", &["attacker.example"]).is_none());
}

// The edge: the scope middleware in front of a small router.

#[utoipa::path(get, path = "/test/scope/page", responses((status = 200)))]
async fn page() -> Response {
    let mut headers = HeaderMap::new();
    CookiePolicy::new()
        .append_session_pair(
            &mut headers,
            &Token::mint().unwrap().encode(),
            &Token::mint().unwrap().encode(),
            60,
        )
        .unwrap();
    (StatusCode::OK, headers).into_response()
}

#[utoipa::path(post, path = "/test/scope/write", responses((status = 204)))]
async fn write() -> StatusCode {
    StatusCode::NO_CONTENT
}

#[utoipa::path(get, path = "/health/live", responses((status = 200)))]
async fn health_live() -> StatusCode {
    StatusCode::OK
}

#[utoipa::path(get, path = "/health/ready", responses((status = 200)))]
async fn health_ready() -> StatusCode {
    StatusCode::OK
}

#[utoipa::path(get, path = "/health", responses((status = 200)))]
async fn health_summary() -> StatusCode {
    StatusCode::OK
}

const PAGE: RoutePolicy = RoutePolicy::new(
    AuthClass::Public,
    RateLimitClass::None,
    Transport::ControlPlane,
);

/// Settings of an instance whose first-run setup is done: before that every
/// host is served as a local address.
fn completed() -> AppSettings {
    let mut settings = AppSettings::defaults();
    settings.general.setup_completed = true;
    settings
}

fn operator(vars: &[(&str, &str)]) -> OperatorConfig {
    OperatorConfig::load(&EnvironmentSource::from_vars(vars.iter().copied()))
        .unwrap()
        .config
}

struct Edge<S> {
    service: S,
    settings: SettingsHandle,
}

fn edge(
    vars: &[(&str, &str)],
    public_url: Option<&str>,
) -> Edge<impl Service<Request, Response = Response, Error = Infallible, Future: Send> + Clone> {
    let config = operator(vars);
    let mut settings = completed();
    settings.general.public_url = public_url.map(|text| Url::parse(text).unwrap());
    let handle = SettingsHandle::new(settings);
    let router = Routes::<()>::new()
        .route(PAGE, routes!(page))
        .route(PAGE, routes!(write))
        .route(PAGE, routes!(health_live))
        .route(PAGE, routes!(health_ready))
        .route(PAGE, routes!(health_summary))
        .build()
        .unwrap()
        .router;
    let edge = HttpEdge::new(
        Arc::new(TestClock::new(datetime!(2026-12-12 12:00 UTC))),
        TrustedProxies::new(&config.trust_proxy),
        SecurityHeaders::new(&config),
        CsrfGuard::with_address(PublicAddress::new(config.base_url.clone(), handle.clone())),
    );
    Edge {
        service: with_middleware(router, &edge),
        settings: handle,
    }
}

async fn send<S>(service: &S, method: Method, path: &str, headers: &[(&str, &str)]) -> Response
where
    S: Service<Request, Response = Response, Error = Infallible, Future: Send> + Clone,
{
    let mut builder = Request::builder().method(method).uri(path);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder
        .extension(ConnectInfo(SocketAddr::from(([192, 168, 1, 20], 40_000))))
        .body(Body::empty())
        .unwrap();
    service.clone().oneshot(request).await.unwrap()
}

async fn error_code(response: Response) -> String {
    let body = Limited::new(response.into_body(), 64 * 1024)
        .collect()
        .await
        .unwrap()
        .to_bytes();
    let value: Value = serde_json::from_slice(&body).unwrap();
    value["error"]["code"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

fn set_cookies(response: &Response) -> Vec<String> {
    response
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .map(|value| value.to_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn it_unknown_host_is_refused_with_421_before_routing() {
    let app = edge(&[], Some(PUBLIC));
    for host in ["attacker.example", "attacker.example:5487", "nas.lan:5487"] {
        let response = send(
            &app.service,
            Method::GET,
            "/test/scope/page",
            &[("host", host)],
        )
        .await;
        assert_eq!(response.status(), StatusCode::MISDIRECTED_REQUEST, "{host}");
        assert!(set_cookies(&response).is_empty());
        assert!(response.headers().contains_key("content-security-policy"));
        assert!(!response.headers().contains_key(STRICT_TRANSPORT_SECURITY));
        assert_eq!(error_code(response).await, "HOST_NOT_ALLOWED");
    }
    let missing = send(&app.service, Method::GET, "/test/scope/page", &[]).await;
    assert_eq!(missing.status(), StatusCode::MISDIRECTED_REQUEST);
    let unrouted = send(
        &app.service,
        Method::GET,
        "/nope",
        &[("host", "attacker.example")],
    )
    .await;
    assert_eq!(unrouted.status(), StatusCode::MISDIRECTED_REQUEST);
}

#[tokio::test]
async fn it_unknown_host_navigation_gets_an_html_page() {
    let app = edge(&[], Some(PUBLIC));
    let response = send(
        &app.service,
        Method::GET,
        "/test/scope/page",
        &[
            ("host", "attacker.example"),
            ("sec-fetch-mode", "navigate"),
            ("accept", "text/html,application/xhtml+xml"),
        ],
    )
    .await;
    assert_eq!(response.status(), StatusCode::MISDIRECTED_REQUEST);
    assert!(set_cookies(&response).is_empty());
    assert!(response.headers()["content-type"]
        .to_str()
        .unwrap()
        .starts_with("text/html"));
    let body = Limited::new(response.into_body(), 64 * 1024)
        .collect()
        .await
        .unwrap()
        .to_bytes();
    let page = String::from_utf8(body.to_vec()).unwrap();
    assert!(page.contains("attacker.example"));
    assert!(!page.contains("files.example.com"));

    let api = send(
        &app.service,
        Method::GET,
        "/test/scope/page",
        &[("host", "attacker.example"), ("accept", "application/json")],
    )
    .await;
    assert_eq!(api.status(), StatusCode::MISDIRECTED_REQUEST);
    assert_eq!(error_code(api).await, "HOST_NOT_ALLOWED");
}

#[tokio::test]
async fn it_health_is_reachable_with_any_host() {
    let app = edge(&[], Some(PUBLIC));
    for path in ["/health/live", "//health/live", "/health/ready", "/health"] {
        for host in [Some("attacker.example"), None, Some("files.example.com")] {
            let headers: Vec<(&str, &str)> = host.map(|host| ("host", host)).into_iter().collect();
            let response = send(&app.service, Method::GET, path, &headers).await;
            assert_ne!(
                response.status(),
                StatusCode::MISDIRECTED_REQUEST,
                "{path} {host:?}"
            );
        }
    }
    let write = send(
        &app.service,
        Method::POST,
        "/health/live",
        &[("host", "attacker.example")],
    )
    .await;
    assert_eq!(write.status(), StatusCode::MISDIRECTED_REQUEST);
}

#[tokio::test]
async fn it_secure_cookie_and_hsts_are_decided_per_request() {
    let app = edge(&[], Some(PUBLIC));
    let public = send(
        &app.service,
        Method::GET,
        "/test/scope/page",
        &[("host", "files.example.com")],
    )
    .await;
    assert_eq!(public.status(), StatusCode::OK);
    assert_eq!(
        public.headers()[STRICT_TRANSPORT_SECURITY],
        "max-age=31536000"
    );
    let cookies = set_cookies(&public);
    assert_eq!(cookies.len(), 2);
    assert!(
        cookies
            .iter()
            .all(|cookie| cookie.starts_with("__Host-palmyra_") && cookie.contains("; Secure")),
        "{cookies:?}"
    );

    let local = send(
        &app.service,
        Method::GET,
        "/test/scope/page",
        &[("host", "192.168.1.50:5487")],
    )
    .await;
    assert_eq!(local.status(), StatusCode::OK);
    assert!(!local.headers().contains_key(STRICT_TRANSPORT_SECURITY));
    let cookies = set_cookies(&local);
    assert_eq!(cookies.len(), 2);
    assert!(
        cookies
            .iter()
            .all(|cookie| cookie.starts_with("palmyra_") && !cookie.contains("Secure")),
        "{cookies:?}"
    );
    assert!(
        cookies.iter().all(|cookie| !cookie.contains("Domain")),
        "{cookies:?}"
    );
    assert!(cookies[0].ends_with("; HttpOnly"), "{cookies:?}");
}

#[tokio::test]
async fn it_trusted_proxy_forwarded_https_makes_local_cookies_secure() {
    let app = edge(&[("PALMYRA_TRUST_PROXY", "192.168.1.20")], Some(PUBLIC));
    let response = send(
        &app.service,
        Method::GET,
        "/test/scope/page",
        &[
            ("host", "palmyra.example.lan.invalid"),
            ("x-forwarded-proto", "https"),
        ],
    )
    .await;
    assert_eq!(response.status(), StatusCode::MISDIRECTED_REQUEST);

    let forwarded = send(
        &app.service,
        Method::GET,
        "/test/scope/page",
        &[
            ("host", "192.168.1.50"),
            ("x-forwarded-for", "192.168.1.77"),
            ("x-forwarded-proto", "https"),
        ],
    )
    .await;
    assert_eq!(forwarded.status(), StatusCode::OK);
    assert!(set_cookies(&forwarded)
        .iter()
        .all(|cookie| cookie.contains("; Secure")));
    assert!(!forwarded.headers().contains_key(STRICT_TRANSPORT_SECURITY));

    // In automatic mode (the default) a private peer is a forwarding peer.
    let automatic = edge(&[], Some(PUBLIC));
    let response = send(
        &automatic.service,
        Method::GET,
        "/test/scope/page",
        &[("host", "192.168.1.50"), ("x-forwarded-proto", "https")],
    )
    .await;
    assert!(set_cookies(&response)
        .iter()
        .all(|cookie| cookie.starts_with("__Host-palmyra_") && cookie.contains("; Secure")));

    // With proxies off the same header is ignored.
    let untrusted = edge(&[("PALMYRA_TRUST_PROXY", "off")], Some(PUBLIC));
    let response = send(
        &untrusted.service,
        Method::GET,
        "/test/scope/page",
        &[("host", "192.168.1.50"), ("x-forwarded-proto", "https")],
    )
    .await;
    assert!(set_cookies(&response)
        .iter()
        .all(|cookie| cookie.starts_with("palmyra_") && !cookie.contains("Secure")));
}

#[tokio::test]
async fn it_forwarded_host_counts_only_from_a_forwarding_peer_and_only_for_the_public_host() {
    let app = edge(&[("PALMYRA_TRUST_PROXY", "192.168.1.20")], Some(PUBLIC));
    let forwarded = |host: &'static str| {
        let service = app.service.clone();
        async move {
            send(
                &service,
                Method::GET,
                "/test/scope/page",
                &[("host", "attacker.example"), ("x-forwarded-host", host)],
            )
            .await
            .status()
        }
    };
    assert_eq!(forwarded("files.example.com").await, StatusCode::OK);
    assert_eq!(
        forwarded("other.example.com").await,
        StatusCode::MISDIRECTED_REQUEST
    );

    // The peer of `send` is not a forwarding peer when proxies are off.
    let off = edge(&[("PALMYRA_TRUST_PROXY", "off")], Some(PUBLIC));
    let response = send(
        &off.service,
        Method::GET,
        "/test/scope/page",
        &[
            ("host", "attacker.example"),
            ("x-forwarded-host", "files.example.com"),
        ],
    )
    .await;
    assert_eq!(response.status(), StatusCode::MISDIRECTED_REQUEST);
}

#[tokio::test]
async fn it_before_setup_every_host_is_served_as_local() {
    let app = edge(&[], Some(PUBLIC));
    let mut open = AppSettings::defaults();
    open.general.public_url = Some(Url::parse(PUBLIC).unwrap());
    app.settings.replace_for_test(open);
    let response = send(
        &app.service,
        Method::GET,
        "/test/scope/page",
        &[("host", "attacker.example")],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(!response.headers().contains_key(STRICT_TRANSPORT_SECURITY));
    assert!(set_cookies(&response)
        .iter()
        .all(|cookie| cookie.starts_with("palmyra_") && !cookie.contains("Secure")));

    let mut done = completed();
    done.general.public_url = Some(Url::parse(PUBLIC).unwrap());
    app.settings.replace_for_test(done);
    let response = send(
        &app.service,
        Method::GET,
        "/test/scope/page",
        &[("host", "attacker.example")],
    )
    .await;
    assert_eq!(response.status(), StatusCode::MISDIRECTED_REQUEST);
}

#[tokio::test]
async fn it_cross_scope_post_is_refused_by_origin() {
    let app = edge(&[], Some(PUBLIC));
    let token = Token::mint().unwrap().encode();
    let token = token.expose_secret();
    let post = |host: &'static str, origin: &'static str| {
        // The browser keeps the CSRF cookie as `__Host-palmyra_csrf` on the
        // https public address and under its plain name on local http.
        let name = browser::name(CSRF_COOKIE, host == "files.example.com");
        let cookie = format!("{name}={token}");
        let token = token.clone();
        let service = app.service.clone();
        async move {
            send(
                &service,
                Method::POST,
                "/test/scope/write",
                &[
                    ("host", host),
                    ("origin", origin),
                    ("cookie", cookie.as_str()),
                    (CSRF_HEADER.as_str(), token.as_str()),
                ],
            )
            .await
        }
    };
    assert_eq!(
        post("files.example.com", PUBLIC).await.status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        post("192.168.1.50:5487", "http://192.168.1.50:5487")
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    for (host, origin) in [
        ("192.168.1.50:5487", PUBLIC),
        ("files.example.com", "http://192.168.1.50:5487"),
        ("192.168.1.50:5487", "http://localhost:5487"),
        ("localhost:5487", "http://192.168.1.50:5487"),
    ] {
        let response = post(host, origin).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{host} {origin}");
        assert_eq!(error_code(response).await, "ORIGIN_NOT_ALLOWED");
    }
}

#[tokio::test]
async fn it_public_url_change_takes_effect_without_restart() {
    let app = edge(&[], None);
    assert_eq!(
        send(
            &app.service,
            Method::GET,
            "/test/scope/page",
            &[("host", "files.example.com")]
        )
        .await
        .status(),
        StatusCode::MISDIRECTED_REQUEST
    );
    let mut next = completed();
    next.general.public_url = Some(Url::parse(PUBLIC).unwrap());
    app.settings.replace_for_test(next);
    let response = send(
        &app.service,
        Method::GET,
        "/test/scope/page",
        &[("host", "files.example.com")],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.headers().contains_key(STRICT_TRANSPORT_SECURITY));

    let mut off = completed();
    off.general.allowed_ips = vec!["100.100.53.0/24".to_owned()];
    app.settings.replace_for_test(off);
    assert_eq!(
        send(
            &app.service,
            Method::GET,
            "/test/scope/page",
            &[("host", "192.168.1.50:5487")]
        )
        .await
        .status(),
        StatusCode::MISDIRECTED_REQUEST
    );
    assert_eq!(
        send(
            &app.service,
            Method::GET,
            "/test/scope/page",
            &[("host", "127.0.0.1:5487")]
        )
        .await
        .status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn it_operator_base_url_wins_over_the_setting() {
    let app = edge(
        &[("PALMYRA_BASE_URL", "https://env.example.com/palmyra")],
        Some(PUBLIC),
    );
    assert_eq!(
        send(
            &app.service,
            Method::GET,
            "/test/scope/page",
            &[("host", "env.example.com")]
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        send(
            &app.service,
            Method::GET,
            "/test/scope/page",
            &[("host", "files.example.com")]
        )
        .await
        .status(),
        StatusCode::MISDIRECTED_REQUEST
    );
}

#[test]
fn unit_request_scope_is_exposed_to_handlers() {
    let address = snapshot(Some(PUBLIC), ANY, &[]);
    let scope = classify(
        parse_authority("files.example.com").as_ref(),
        &address,
        false,
    );
    let mut extensions = http::Extensions::new();
    assert!(!super::single_sign_on_allowed(&extensions));
    extensions.insert(scope.clone());
    assert_eq!(RequestScope::of(&extensions), Some(&scope));
    assert!(super::single_sign_on_allowed(&extensions));
}
