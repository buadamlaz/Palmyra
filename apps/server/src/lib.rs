#[cfg(not(unix))]
compile_error!("Palmyra runs on Unix-like operating systems only");

mod app;
pub mod cli;
mod config;
mod domain;
mod features;
mod infra;
mod storage;

pub use app::{lifecycle, openapi};
pub use config::{EnvironmentSource, OperatorConfig};
pub use domain::clock::{Clock, TestClock};
pub use domain::error_code::ErrorCode;
pub use features::identity_providers;
pub use features::transfers::classify::{Classification, RetryClass};
pub use infra::telemetry::write_startup_failure;
