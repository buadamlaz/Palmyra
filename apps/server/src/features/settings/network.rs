//! The rules for the administrator-chosen public address, the extra local
//! host names and the allowed IP addresses. Each is validated here once, so
//! the settings patch, first-run setup, the environment and the startup
//! decoder accept exactly the same values.

use std::net::IpAddr;

use ipnet::IpNet;
use url::{Host, Url};

/// The most extra local host names an administrator can list.
pub const MAX_LAN_HOSTNAMES: usize = 10;

/// The most networks `allowed_ips` and `PALMYRA_ALLOWED_IPS` can list.
pub const MAX_ALLOWED_IPS: usize = 32;

/// Normalises one allowed network: an IP address or a CIDR range, with the
/// host bits cleared (`192.168.1.1/24` is `192.168.1.0/24`, `100.100.53.10`
/// is `100.100.53.10/32`).
pub fn normalize_allowed_network(text: &str) -> Option<IpNet> {
    let text = text.trim();
    let network = text
        .parse::<IpNet>()
        .ok()
        .or_else(|| text.parse::<IpAddr>().ok().map(IpNet::from))?;
    Some(match network {
        IpNet::V4(v4) => IpNet::V4(v4.trunc()),
        IpNet::V6(v6) => IpNet::V6(v6.trunc()),
    })
}

/// The instance may be opened at `address`: an empty list allows every address.
pub fn allows_ip(networks: &[IpNet], address: IpAddr) -> bool {
    let address = address.to_canonical();
    networks.is_empty() || networks.iter().any(|network| network.contains(&address))
}

const MAX_PUBLIC_URL_CHARS: usize = 2048;
const MAX_HOSTNAME_CHARS: usize = 253;
const MAX_LABEL_CHARS: usize = 63;

/// Normalises a public address to its origin: `https://host[:port]`, the host
/// lower-cased, a trailing dot and the scheme's default port removed, no
/// trailing slash. A path, query, fragment or user information is refused,
/// and `http` is allowed only for a local host (see [`is_local_http_host`]):
/// an address on the internet needs `https`.
pub fn normalize_public_url(text: &str) -> Option<String> {
    if text.is_empty()
        || text.chars().count() > MAX_PUBLIC_URL_CHARS
        || text
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
        || text.contains(['?', '#', '@', '\\'])
    {
        return None;
    }
    let url = Url::parse(text).ok()?;
    let scheme = url.scheme();
    if !matches!(scheme, "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
    {
        return None;
    }
    let host = match url.host()? {
        Host::Domain(domain) => {
            let domain = domain.strip_suffix('.').unwrap_or(domain);
            if !is_dns_name(domain) {
                return None;
            }
            Host::Domain(domain.to_owned())
        }
        Host::Ipv4(address) => Host::Ipv4(address),
        Host::Ipv6(address) => Host::Ipv6(address),
    };
    if scheme == "http" && !is_local_http_host(&host) {
        return None;
    }
    // Port 0 is not a port a browser can connect to: every link would break.
    if url.port() == Some(0) {
        return None;
    }
    let mut origin = format!("{scheme}://{host}");
    if let Some(port) = url.port() {
        origin.push(':');
        origin.push_str(&port.to_string());
    }
    Some(origin)
}

/// Normalises one extra local host name: a DNS name (not an IP literal),
/// lower-cased, without a trailing dot.
pub fn normalize_lan_hostname(text: &str) -> Option<String> {
    let lowered = text.to_ascii_lowercase();
    let name = lowered.strip_suffix('.').unwrap_or(&lowered);
    if !is_dns_name(name) || name.parse::<IpAddr>().is_ok() || looks_numeric(name) {
        return None;
    }
    Some(name.to_owned())
}

/// Name suffixes that only resolve inside a local network.
const LOCAL_NAME_SUFFIXES: [&str; 5] =
    [".local", ".lan", ".home.arpa", ".internal", ".localdomain"];

/// A host a public address may name with plain `http`: loopback, a private
/// IP literal, a single-label name (`nas`) or a name under a suffix that only
/// resolves on a local network (`palmyra.lan`). Plain http on the local
/// network is an accepted risk; anything reachable from the internet needs
/// https.
pub fn is_local_http_host<S: AsRef<str>>(host: &Host<S>) -> bool {
    match host {
        Host::Domain(domain) => {
            let domain = domain.as_ref();
            is_loopback_host(host)
                || !domain.contains('.')
                || LOCAL_NAME_SUFFIXES
                    .iter()
                    .any(|suffix| domain.ends_with(suffix) && domain.len() > suffix.len())
        }
        Host::Ipv4(address) => is_private_ip(IpAddr::V4(*address)),
        Host::Ipv6(address) => is_private_ip(IpAddr::V6(*address)),
    }
}

/// A host name that can resolve outside the local network: neither an IP
/// literal nor a local name.
pub fn is_public_domain<S: AsRef<str>>(host: &Host<S>) -> bool {
    matches!(host, Host::Domain(_)) && !is_local_http_host(host)
}

/// `localhost` and every loopback IP literal.
pub fn is_loopback_host<S: AsRef<str>>(host: &Host<S>) -> bool {
    match host {
        Host::Domain(domain) => domain.as_ref().eq_ignore_ascii_case("localhost"),
        Host::Ipv4(address) => address.is_loopback(),
        Host::Ipv6(address) => IpAddr::V6(*address).to_canonical().is_loopback(),
    }
}

/// Loopback, RFC 1918, link-local and IPv6 unique-local addresses: the
/// literals a household network reaches this instance by.
pub fn is_private_ip(address: IpAddr) -> bool {
    match address.to_canonical() {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            v6.is_loopback() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
    }
}

fn is_dns_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_HOSTNAME_CHARS
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= MAX_LABEL_CHARS
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
}

// A name whose last label is all digits is read as an IPv4 address by
// browsers, so it can never be a host name.
fn looks_numeric(name: &str) -> bool {
    name.rsplit('.')
        .next()
        .is_some_and(|label| label.bytes().all(|byte| byte.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use rstest::rstest;

    use super::{is_private_ip, normalize_lan_hostname, normalize_public_url};

    #[rstest]
    #[case("https://files.example.com", "https://files.example.com")]
    #[case("https://files.example.com/", "https://files.example.com")]
    #[case("HTTPS://Files.Example.COM", "https://files.example.com")]
    #[case("https://files.example.com.", "https://files.example.com")]
    #[case("https://files.example.com:443", "https://files.example.com")]
    #[case("https://files.example.com:8443/", "https://files.example.com:8443")]
    #[case("https://203.0.113.9", "https://203.0.113.9")]
    #[case("https://[2001:db8::1]:8443", "https://[2001:db8::1]:8443")]
    #[case("http://localhost:5487", "http://localhost:5487")]
    #[case("http://127.0.0.1:5487/", "http://127.0.0.1:5487")]
    #[case("http://[::1]:5487", "http://[::1]:5487")]
    #[case("http://localhost:80", "http://localhost")]
    #[case("http://192.168.1.50:8080", "http://192.168.1.50:8080")]
    #[case("http://10.0.0.5", "http://10.0.0.5")]
    #[case("http://172.16.4.2:5487/", "http://172.16.4.2:5487")]
    #[case("http://[fd00::1]:8080", "http://[fd00::1]:8080")]
    #[case("http://nas:8080", "http://nas:8080")]
    #[case("http://Palmyra.LAN", "http://palmyra.lan")]
    #[case("http://files.home.arpa", "http://files.home.arpa")]
    #[case("http://box.local:5487", "http://box.local:5487")]
    fn unit_public_url_is_normalized_to_its_origin(#[case] input: &str, #[case] expected: &str) {
        assert_eq!(normalize_public_url(input).as_deref(), Some(expected));
    }

    #[rstest]
    #[case::empty("")]
    #[case::relative("/palmyra")]
    #[case::bare_host("files.example.com")]
    #[case::path("https://files.example.com/palmyra")]
    #[case::path_slash("https://files.example.com/palmyra/")]
    #[case::query("https://files.example.com/?a=1")]
    #[case::empty_query("https://files.example.com?")]
    #[case::fragment("https://files.example.com/#top")]
    #[case::empty_fragment("https://files.example.com#")]
    #[case::userinfo("https://user:pass@files.example.com")]
    #[case::user("https://user@files.example.com")]
    #[case::http_public("http://files.example.com")]
    #[case::http_public_ip("http://203.0.113.9")]
    #[case::http_public_ipv6("http://[2001:db8::1]")]
    #[case::http_not_private("http://172.32.0.1")]
    #[case::http_lookalike("http://evil-lan.com")]
    #[case::http_local_in_middle("http://files.local.example.com")]
    #[case::ftp("ftp://files.example.com")]
    #[case::javascript("javascript:alert(1)")]
    #[case::space("https://files example.com")]
    #[case::leading_space(" https://files.example.com")]
    #[case::newline("https://files.example.com\n")]
    #[case::backslash("https:\\\\files.example.com")]
    #[case::underscore("https://files_x.example.com")]
    #[case::no_host("https://")]
    #[case::port_zero("https://files.example.com:0")]
    #[case::port_zero_local("http://192.168.1.50:0")]
    fn unit_public_url_rejects_everything_but_an_origin(#[case] input: &str) {
        assert_eq!(normalize_public_url(input), None, "{input:?}");
    }

    #[rstest]
    #[case("palmyra.lan", "palmyra.lan")]
    #[case("Palmyra.LAN.", "palmyra.lan")]
    #[case("nas", "nas")]
    #[case("files-1.home.arpa", "files-1.home.arpa")]
    fn unit_lan_hostname_is_normalized(#[case] input: &str, #[case] expected: &str) {
        assert_eq!(normalize_lan_hostname(input).as_deref(), Some(expected));
    }

    #[rstest]
    #[case::empty("")]
    #[case::ipv4("192.168.1.50")]
    #[case::ipv6("fd00::1")]
    #[case::bracketed("[fd00::1]")]
    #[case::numeric_tail("host.123")]
    #[case::port("palmyra.lan:5487")]
    #[case::scheme("http://palmyra.lan")]
    #[case::wildcard("*.lan")]
    #[case::underscore("my_nas.lan")]
    #[case::hyphen_edge("-nas.lan")]
    #[case::empty_label("nas..lan")]
    #[case::space("nas lan")]
    #[case::unicode("nås.lan")]
    fn unit_lan_hostname_rejects_non_names(#[case] input: &str) {
        assert_eq!(normalize_lan_hostname(input), None, "{input:?}");
    }

    #[rstest]
    #[case("127.0.0.1", true)]
    #[case("10.1.2.3", true)]
    #[case("172.16.0.1", true)]
    #[case("172.31.255.255", true)]
    #[case("192.168.1.50", true)]
    #[case("169.254.1.1", true)]
    #[case("::1", true)]
    #[case("fd00::1", true)]
    #[case("fc00::1", true)]
    #[case("fe80::1", true)]
    #[case("::ffff:192.168.1.50", true)]
    #[case("172.32.0.1", false)]
    #[case("8.8.8.8", false)]
    #[case("0.0.0.0", false)]
    #[case("::", false)]
    #[case("2001:db8::1", false)]
    #[case("::ffff:8.8.8.8", false)]
    fn unit_private_ip_ranges(#[case] address: &str, #[case] private: bool) {
        assert_eq!(is_private_ip(address.parse::<IpAddr>().unwrap()), private);
    }
}
