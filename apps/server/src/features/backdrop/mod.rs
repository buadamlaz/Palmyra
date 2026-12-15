//! The photo behind the receive-link pages: Bing's picture of the day, fetched
//! by the server and served from this instance, so a visitor never talks to
//! Bing and the page's CSP stays `img-src 'self'`. When no picture could be
//! fetched the web app shows its bundled default instead.

pub mod routes;
pub mod service;

pub use service::BackdropService;
