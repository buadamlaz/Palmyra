//! Anonymous access to a share through its public link: the page metadata,
//! password authorization into a per-share grant, browsing the shared tree
//! and downloading the files below it, one by one or as a ZIP archive.

mod card;
mod error;
mod model;
mod repo;
pub mod routes;
mod service;

pub use card::LinkCards;
pub use service::PublicShareService;
