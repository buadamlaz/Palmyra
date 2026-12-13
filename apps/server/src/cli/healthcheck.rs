//! `palmyra healthcheck`: the container HEALTHCHECK probe.
//!
//! The runtime image is distroless (no shell, no curl), so the binary probes
//! itself: one plain HTTP/1.1 request to `/health/live` on the configured
//! port, over loopback when the server listens on every address.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::process::ExitCode;
use std::time::Duration;

use crate::config::{EnvironmentSource, OperatorConfig};

const TIMEOUT: Duration = Duration::from_secs(3);
const REQUEST: &[u8] = b"GET /health/live HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";

pub fn run() -> ExitCode {
    let Ok(loaded) = OperatorConfig::load(&EnvironmentSource::from_process()) else {
        eprintln!("healthcheck: configuration is invalid");
        return ExitCode::FAILURE;
    };
    let address = SocketAddr::new(probe_host(loaded.config.host), loaded.config.port);
    match probe(address) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => {
            eprintln!("healthcheck: {address} did not answer 200");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("healthcheck: {address}: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The address to dial: a wildcard listen address is reached over loopback.
fn probe_host(host: IpAddr) -> IpAddr {
    match host {
        IpAddr::V4(v4) if v4.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(v6) if v6.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        other => other,
    }
}

fn probe(address: SocketAddr) -> std::io::Result<bool> {
    let mut stream = TcpStream::connect_timeout(&address, TIMEOUT)?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    stream.write_all(REQUEST)?;
    let mut head = [0_u8; 16];
    let mut read = 0;
    while read < head.len() {
        let n = stream.read(&mut head[read..])?;
        if n == 0 {
            break;
        }
        read += n;
    }
    Ok(is_ok_status(&head[..read]))
}

/// `HTTP/1.1 200 ...` (or `HTTP/1.0 200`).
fn is_ok_status(head: &[u8]) -> bool {
    head.starts_with(b"HTTP/1.") && head.get(8..13) == Some(b" 200 ".as_slice())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcard_hosts_are_probed_over_loopback() {
        assert_eq!(
            probe_host(IpAddr::V4(Ipv4Addr::UNSPECIFIED)),
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        );
        assert_eq!(
            probe_host(IpAddr::V6(Ipv6Addr::UNSPECIFIED)),
            IpAddr::V6(Ipv6Addr::LOCALHOST)
        );
        let lan = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 2));
        assert_eq!(probe_host(lan), lan);
    }

    #[test]
    fn only_a_200_status_line_is_healthy() {
        assert!(is_ok_status(b"HTTP/1.1 200 OK\r\n"));
        assert!(!is_ok_status(b"HTTP/1.1 503 Service"));
        assert!(!is_ok_status(b"HTTP/1.1 2000"));
        assert!(!is_ok_status(b""));
    }

    #[test]
    fn a_closed_port_is_unhealthy() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        assert!(probe(address).is_err());
    }

    #[test]
    fn a_server_answering_200_is_healthy() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0_u8; 256];
            let _ = stream.read(&mut request).unwrap();
            stream
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n")
                .unwrap();
        });
        assert!(probe(address).unwrap());
        server.join().unwrap();
    }
}
