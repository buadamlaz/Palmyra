pub mod class;
pub mod error;
pub mod key;
pub mod layer;
pub mod limiter;

pub use class::RateLimitClass;
pub use error::RetryAfter;
#[cfg(test)]
pub use error::Throttled;
#[cfg(test)]
pub use key::PublicScope;
pub use key::{MfaPendingToken, NormalizedAccount, RateLimitPrincipal};
pub use layer::{PrincipalAdmission, RateLimitGate};
pub use limiter::RateLimiter;

#[cfg(test)]
mod tests;
