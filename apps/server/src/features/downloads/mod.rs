pub mod archive;
mod error;
mod model;
pub mod owner_archive;
pub mod routes;
mod service;
mod stream;
pub(crate) mod walk;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        unused_imports,
        reason = "the pure ZIP64 writer is consumed by the archive endpoint task"
    )
)]
pub mod zip;

#[cfg(test)]
mod tests;

pub(crate) use error::DownloadError;
pub use service::DownloadService;
pub(crate) use service::{Delivery, DownloadRequest};
