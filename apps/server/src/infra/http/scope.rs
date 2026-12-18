//! The access scope of a request, decided from its `Host` alone.
//!
//! The client address cannot tell the public address from the household
//! network: a tunnel connector sits on that network, so every tunnelled
//! request arrives from a private peer. The authority the browser asked for
//! can: it is the configured public host, a local name, an IP literal inside
//! the allowed addresses (every address unless `allowed_ips` lists some), or
//! something else. Anything else is refused with 421 before routing. Names
//! are never accepted by default, which stops DNS rebinding (an attacker's
//! name resolving to a LAN address); an IP literal cannot be rebound.
//!
//! The scope then decides the accepted CSRF origin, the `Secure` cookie flag
//! and HSTS for that one response. It never decides a link: links are always
//! built from the configured public address.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::OnceLock;
use std::time::Instant;

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use http::header::{HeaderName, HOST};
use http::{HeaderMap, Method, Uri};
use url::{Host, Url};

use super::cookies;
use super::error::ApiError;
use super::headers::CspNonce;
use super::path::normalized_path;
use super::proxy::{
    is_cloudflare, resolve_auto, socket_peer, ForwardedProto, ResolvedClient, TrustedProxies,
};
use super::request_id::{tag_error, RequestId};
use crate::domain::error_code::ErrorCode;
use crate::features::settings::address::{display, AddressSnapshot, PublicAddress};
use crate::features::settings::network::{allows_ip, is_private_ip, is_public_domain};

const X_FORWARDED_HOST: HeaderName = HeaderName::from_static("x-forwarded-host");
const X_FORWARDED_PROTO: HeaderName = HeaderName::from_static("x-forwarded-proto");

/// When the last "unknown Host" warning was logged (seconds since the epoch),
/// so a misconfigured proxy produces one line a minute, not one per request.
static LAST_UNKNOWN_HOST_WARNING: AtomicU64 = AtomicU64::new(0);
/// Monotonic origin for the warning throttle (rate limiting a log line needs no wall clock).
static WARNING_EPOCH: OnceLock<Instant> = OnceLock::new();
const UNKNOWN_HOST_WARNING_INTERVAL_SECS: u64 = 60;
/// A plain-http request to a public IP literal has been reported (once per process).
static PLAIN_HTTP_PUBLIC_IP_WARNED: AtomicBool = AtomicBool::new(false);

/// Reachable with any `Host`: container and load-balancer probes.
const HEALTH_PATHS: [&str; 3] = ["/health", "/health/live", "/health/ready"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessScope {
    /// The configured public host (or, with none configured, the default base URL host).
    Public,
    /// `localhost`, an allowed IP literal or an extra local name.
    Local,
    /// Any other host; only a health probe gets this far.
    Unknown,
}

/// What the edge decided about one request, available to handlers as a
/// request extension and to the outer layers as a response extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestScope {
    access: AccessScope,
    origin: Option<url::Origin>,
    secure: bool,
    hsts: bool,
    public_url: Option<Url>,
}

impl RequestScope {
    pub fn of(extensions: &http::Extensions) -> Option<&Self> {
        extensions.get::<Self>()
    }

    pub const fn access(&self) -> AccessScope {
        self.access
    }

    /// The only `Origin` a state-changing request of this scope may carry.
    pub const fn origin(&self) -> Option<&url::Origin> {
        self.origin.as_ref()
    }

    #[cfg(test)]
    /// Cookies set on this response carry `Secure`.
    pub const fn secure(&self) -> bool {
        self.secure
    }

    /// This response carries `Strict-Transport-Security`.
    pub const fn hsts(&self) -> bool {
        self.hsts
    }

    #[cfg(test)]
    /// The configured public address (`PALMYRA_BASE_URL` or the `public_url`
    /// setting); `None` when only the local default is in effect.
    pub const fn public_url(&self) -> Option<&Url> {
        self.public_url.as_ref()
    }

    /// The public address names a public domain.
    pub fn has_public_domain(&self) -> bool {
        self.public_url
            .as_ref()
            .and_then(Url::host)
            .is_some_and(|host| is_public_domain(&host))
    }

    /// The configured public address as the API shows it.
    pub fn public_url_text(&self) -> Option<String> {
        self.public_url.as_ref().map(display)
    }

    /// Single sign-on runs only on the public address once one is configured:
    /// its redirect URI and binding cookie live there.
    pub fn single_sign_on_allowed(&self) -> bool {
        self.public_url.is_none() || self.access == AccessScope::Public
    }
}

/// Single sign-on is allowed for this request. A request that did not pass
/// the edge has no scope and is refused.
pub fn single_sign_on_allowed(extensions: &http::Extensions) -> bool {
    RequestScope::of(extensions).is_some_and(RequestScope::single_sign_on_allowed)
}

pub fn public_url_only() -> ApiError {
    ApiError::new(ErrorCode::ProviderPublicUrlOnly)
}

#[derive(Debug, Clone)]
pub struct HostPolicy {
    address: PublicAddress,
    proxies: TrustedProxies,
}

impl HostPolicy {
    pub const fn new(address: PublicAddress, proxies: TrustedProxies) -> Self {
        Self { address, proxies }
    }

    /// A peer whose forwarding headers may be read: an allow-listed proxy,
    /// or in automatic mode Cloudflare's edge and any private peer.
    fn forwarding_peer(&self, peer: IpAddr) -> bool {
        self.proxies.is_trusted(peer)
            || (self.proxies.automatic() && (is_cloudflare(peer) || is_private_ip(peer)))
    }

    /// In automatic mode a forwarding peer's `X-Forwarded-Proto: https`
    /// (a TLS-terminating proxy in front of a fresh install) marks the
    /// request as https, so setup behind Caddy or a tunnel gets a matching
    /// origin and `Secure` cookies.
    fn forwarded_https_from_peer(&self, request: &http::request::Parts) -> bool {
        if !self.proxies.automatic() {
            return false;
        }
        socket_peer(&request.extensions).is_some_and(|peer| self.forwarding_peer(peer))
            && request
                .headers
                .get_all(X_FORWARDED_PROTO)
                .iter()
                .next_back()
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.rsplit(',').next())
                .is_some_and(|proto| proto.trim().eq_ignore_ascii_case("https"))
    }

    /// A reverse proxy that rewrites `Host` (nginx without
    /// `proxy_set_header Host $host`) still names the original host in
    /// `X-Forwarded-Host`. From a forwarding peer that value is accepted only
    /// when it is exactly the configured public host, so it can turn such a
    /// request into a public one and nothing else; links never come from it.
    fn forwarded_public(&self, request: &http::request::Parts) -> Option<RequestScope> {
        let peer = socket_peer(&request.extensions)?;
        if !self.forwarding_peer(peer) {
            return None;
        }
        let mut values = request.headers.get_all(X_FORWARDED_HOST).iter();
        let value = values.next()?;
        if values.next().is_some() {
            return None;
        }
        let last = value.to_str().ok()?.rsplit(',').next()?.trim();
        let authority = parse_authority(last)?;
        let forwarded_https = request
            .extensions
            .get::<ResolvedClient>()
            .and_then(ResolvedClient::forwarded_proto)
            == Some(ForwardedProto::Https);
        let scope = classify(Some(&authority), &self.address.snapshot(), forwarded_https);
        (scope.access == AccessScope::Public).then_some(scope)
    }

    /// Automatic proxy mode: a request from Cloudflare's edge, or from a
    /// private peer that asked for the public host (a tunnel connector or a
    /// reverse proxy in front of this instance), carries the visitor's address
    /// in its forwarded headers. A request on a local address never does: the
    /// household or office network keeps its own peer address.
    fn forwarded_client(&self, scope: &RequestScope, request: &Request) -> Option<ResolvedClient> {
        if !self.proxies.automatic() {
            return None;
        }
        let client = request.extensions().get::<ResolvedClient>()?;
        if client.via_trusted_proxy() {
            return None;
        }
        let peer = client.ip();
        let proxied =
            is_cloudflare(peer) || (scope.access == AccessScope::Public && is_private_ip(peer));
        if !proxied {
            return None;
        }
        resolve_auto(request.headers())
    }

    pub fn classify(&self, request: &http::request::Parts) -> RequestScope {
        let forwarded_https = request
            .extensions
            .get::<ResolvedClient>()
            .and_then(ResolvedClient::forwarded_proto)
            == Some(ForwardedProto::Https)
            || self.forwarded_https_from_peer(request);
        classify(
            request_authority(&request.uri, &request.headers).as_ref(),
            &self.address.snapshot(),
            forwarded_https,
        )
    }
}

pub async fn scope_request(
    State(policy): State<Arc<HostPolicy>>,
    request: Request,
    next: Next,
) -> Response {
    let (parts, body) = request.into_parts();
    let mut scope = policy.classify(&parts);
    if scope.access != AccessScope::Public {
        if let Some(public) = policy.forwarded_public(&parts) {
            scope = public;
        }
    }
    let mut request = Request::from_parts(parts, body);
    if scope.access == AccessScope::Unknown && !is_health_probe(&request) {
        warn_unknown_host(&request);
        let request_id = RequestId::of(&request);
        let mut response = if misdirected::is_navigation(request.method(), request.headers()) {
            let host =
                request_authority(request.uri(), request.headers()).map(|authority| authority.text);
            misdirected::page(
                request.headers(),
                request.extensions().get::<CspNonce>(),
                host.as_deref(),
                request_id.as_ref().map(RequestId::as_str),
            )
        } else {
            tag_error(
                ApiError::new(ErrorCode::HostNotAllowed),
                request_id.as_ref(),
            )
            .into_response()
        };
        cookies::enforce_secure_flag(response.headers_mut(), scope.secure);
        response.extensions_mut().insert(scope);
        return response;
    }
    if scope.access == AccessScope::Local && !scope.secure {
        warn_plain_http_public_ip(&request);
    }
    if let Some(client) = policy.forwarded_client(&scope, &request) {
        tracing::Span::current().record("client_ip", tracing::field::display(client.ip()));
        request.extensions_mut().insert(client);
    }
    cookies::adopt_host_cookies(request.headers_mut(), scope.secure);
    request.extensions_mut().insert(scope.clone());
    let mut response = next.run(request).await;
    cookies::enforce_secure_flag(response.headers_mut(), scope.secure);
    response.extensions_mut().insert(scope);
    response
}

/// Tells the operator, at most once a minute, why requests get 421: usually a
/// reverse proxy that does not pass the browser's `Host` on, or an address
/// that is neither the public one nor a local one.
fn warn_unknown_host(request: &Request) {
    // Offset by one interval so the very first refusal is reported.
    let now = WARNING_EPOCH.get_or_init(Instant::now).elapsed().as_secs()
        + UNKNOWN_HOST_WARNING_INTERVAL_SECS;
    let last = LAST_UNKNOWN_HOST_WARNING.load(Ordering::Relaxed);
    if now.saturating_sub(last) < UNKNOWN_HOST_WARNING_INTERVAL_SECS
        || LAST_UNKNOWN_HOST_WARNING
            .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
    {
        tracing::debug!("request refused: the Host is not an address of this instance");
        return;
    }
    let host = request_authority(request.uri(), request.headers()).map_or_else(
        || "missing or malformed".to_owned(),
        |authority| authority.text,
    );
    tracing::warn!(
        host = %host,
        "request refused with 421: the Host is neither the public address nor a local one; \
         behind a reverse proxy pass the original Host on (nginx: proxy_set_header Host $host), \
         see docs/GUIDE.md#reverse-proxies-and-tunnels"
    );
}

/// Tells the operator once that a browser reached the instance over plain
/// http at an IP address outside the private ranges: passwords and session
/// cookies cross that network unencrypted. Over a VPN such as Tailscale the
/// tunnel encrypts them; on the internet `allowed_ips` should leave it out.
fn warn_plain_http_public_ip(request: &Request) {
    let Some(authority) = request_authority(request.uri(), request.headers()) else {
        return;
    };
    let AuthorityHost::Ip(ip) = authority.host else {
        return;
    };
    if is_private_ip(ip) || PLAIN_HTTP_PUBLIC_IP_WARNED.swap(true, Ordering::Relaxed) {
        return;
    }
    tracing::warn!(
        host = %authority.text,
        "the instance was opened over plain http at an IP address outside the private ranges; \
         passwords and cookies cross that network unencrypted unless a VPN carries it. \
         Limit PALMYRA_ALLOWED_IPS to your own networks or use https"
    );
}

fn is_health_probe(request: &Request) -> bool {
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        return false;
    }
    let path = request.uri().path();
    let normalized = normalized_path(path);
    let path = normalized.as_deref().unwrap_or(path);
    HEALTH_PATHS.contains(&path)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Authority {
    host: AuthorityHost,
    port: Option<u16>,
    /// The authority as sent, lower-cased; the CSRF origin is built from it.
    text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum AuthorityHost {
    /// Lower-case, without a trailing dot.
    Name(String),
    Ip(IpAddr),
}

/// The authority the client asked for: the request target's, else the single
/// `Host` header. Both present and different, a repeated `Host`, or anything
/// that is not a plain `host[:port]` gives `None`.
pub fn request_authority(uri: &Uri, headers: &HeaderMap) -> Option<Authority> {
    let mut values = headers.get_all(HOST).iter();
    let header = values.next();
    if values.next().is_some() {
        return None;
    }
    let header = match header {
        Some(value) => Some(value.to_str().ok()?),
        None => None,
    };
    let target = uri.authority().map(http::uri::Authority::as_str);
    let text = match (target, header) {
        (Some(target), Some(header)) if !target.eq_ignore_ascii_case(header) => return None,
        (Some(text), _) | (None, Some(text)) => text,
        (None, None) => return None,
    };
    parse_authority(text)
}

pub fn parse_authority(text: &str) -> Option<Authority> {
    if text.is_empty()
        || text.len() > 300
        || !text.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b':' | b'[' | b']')
        })
    {
        return None;
    }
    let lowered = text.to_ascii_lowercase();
    let (host, port) = if let Some(rest) = lowered.strip_prefix('[') {
        let (inside, after) = rest.split_once(']')?;
        let address = inside.parse::<Ipv6Addr>().ok()?;
        let port = match after {
            "" => None,
            _ => Some(port(after.strip_prefix(':')?)?),
        };
        (AuthorityHost::Ip(IpAddr::V6(address).to_canonical()), port)
    } else {
        if lowered.contains(['[', ']']) {
            return None;
        }
        let (name, port) = match lowered.split_once(':') {
            Some((name, digits)) => (name, Some(port(digits)?)),
            None => (lowered.as_str(), None),
        };
        let name = name.strip_suffix('.').unwrap_or(name);
        if name.is_empty() || name.split('.').any(str::is_empty) {
            return None;
        }
        let host = match name.parse::<Ipv4Addr>() {
            Ok(address) => AuthorityHost::Ip(IpAddr::V4(address)),
            Err(_) => AuthorityHost::Name(name.to_owned()),
        };
        (host, port)
    };
    Some(Authority {
        host,
        port,
        text: lowered,
    })
}

fn port(digits: &str) -> Option<u16> {
    if digits.is_empty() || digits.len() > 5 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u16>().ok().filter(|port| *port != 0)
}

pub fn classify(
    authority: Option<&Authority>,
    address: &AddressSnapshot,
    forwarded_https: bool,
) -> RequestScope {
    let public_url = || address.configured.clone();
    let unknown = || RequestScope {
        access: AccessScope::Unknown,
        origin: None,
        secure: false,
        hsts: false,
        public_url: public_url(),
    };
    let Some(authority) = authority else {
        return unknown();
    };
    let public = &address.effective;
    if is_public_host(authority, public) {
        let https = public.scheme() == "https";
        return RequestScope {
            access: AccessScope::Public,
            origin: Some(public.origin()),
            secure: https || forwarded_https,
            hsts: https,
            public_url: public_url(),
        };
    }
    // Before first-run setup every host is served like a local one (a VPS
    // opened by its IP or domain); the host check starts once setup is done.
    if is_local_host(authority, address) || !address.setup_completed {
        let scheme = if forwarded_https { "https" } else { "http" };
        let origin = Url::parse(&format!("{scheme}://{}/", authority.text))
            .ok()
            .map(|url| url.origin())
            .filter(url::Origin::is_tuple);
        return RequestScope {
            access: AccessScope::Local,
            origin,
            secure: forwarded_https,
            hsts: false,
            public_url: public_url(),
        };
    }
    unknown()
}

fn is_public_host(authority: &Authority, public: &Url) -> bool {
    let Some(public_port) = public.port_or_known_default() else {
        return false;
    };
    let host_matches = match (public.host(), &authority.host) {
        (Some(Host::Domain(domain)), AuthorityHost::Name(name)) => {
            domain.strip_suffix('.').unwrap_or(domain) == name
        }
        (Some(Host::Ipv4(expected)), AuthorityHost::Ip(actual)) => IpAddr::V4(expected) == *actual,
        (Some(Host::Ipv6(expected)), AuthorityHost::Ip(actual)) => {
            IpAddr::V6(expected).to_canonical() == *actual
        }
        _ => false,
    };
    // A Host without a port means the default port of the scheme the browser
    // used, which for the public host is the public scheme's: it matches only
    // a public address on that default port.
    let default_port = match public.scheme() {
        "https" => 443,
        _ => 80,
    };
    host_matches && authority.port.unwrap_or(default_port) == public_port
}

fn is_local_host(authority: &Authority, address: &AddressSnapshot) -> bool {
    match &authority.host {
        AuthorityHost::Name(name) if name == "localhost" => true,
        AuthorityHost::Ip(ip) if ip.is_loopback() => true,
        AuthorityHost::Ip(ip) => allows_ip(&address.allowed_ips, *ip),
        AuthorityHost::Name(name) => address.lan_hostnames.iter().any(|extra| extra == name),
    }
}

/// Gives a test request the `Host` a browser would send for `base`, unless it
/// names one already.
#[cfg(test)]
pub(crate) fn with_host<B>(mut request: http::Request<B>, base: &str) -> http::Request<B> {
    if request.uri().authority().is_none() && !request.headers().contains_key(HOST) {
        let host = Url::parse(base)
            .ok()
            .and_then(|url| {
                url.host_str().map(|host| match url.port() {
                    Some(port) => format!("{host}:{port}"),
                    None => host.to_owned(),
                })
            })
            .unwrap_or_default();
        if let Ok(value) = http::HeaderValue::from_str(&host) {
            request.headers_mut().insert(HOST, value);
        }
    }
    request
}

mod misdirected;

#[cfg(test)]
mod tests;
