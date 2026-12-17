pub mod error;
#[cfg(test)]
pub(crate) mod fake_smtp;
pub mod link_mail;
pub mod model;
pub mod owner;
pub mod render;
pub mod repo;
pub mod service;
pub mod transport;

pub use service::{register_jobs, EmailService};
pub use transport::SmtpTransport;
