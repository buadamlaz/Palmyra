//! Anonymous access to a share through its public link: the page metadata,
//! password authorization into a per-share grant, browsing the shared tree
//! and downloading or previewing the files below it.

mod error;
mod model;
mod repo;
pub mod routes;
mod service;

pub use service::PublicShareService;
