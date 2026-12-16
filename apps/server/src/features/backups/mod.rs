//! Backups of the database and the instance key from the Settings page: taken
//! by hand or on a daily, weekly or monthly schedule, kept in the data
//! directory's `backups` folder and downloaded by an administrator. File
//! storage is not part of them; see `docs/GUIDE.md` (Backup and restore).

pub mod job;
pub mod model;
pub mod routes;
pub mod service;
pub mod store;

pub use service::BackupService;
