//! The single source of the rustls crypto provider used by every TLS client and
//! test server in the process.

use rustls::crypto::CryptoProvider;

/// Returns the crypto provider for outbound TLS (S3, identity providers, SMTP).
///
/// rustls 0.23.48 deprecated the *ring* provider because it lacks post-quantum
/// key exchange. Switching to `aws-lc-rs` is tracked separately; until then the
/// deprecation is acknowledged here, in one place, instead of at every call site.
#[allow(
    deprecated,
    reason = "ring provider kept until the aws-lc-rs decision; see module docs"
)]
pub fn crypto_provider() -> CryptoProvider {
    rustls::crypto::ring::default_provider()
}
