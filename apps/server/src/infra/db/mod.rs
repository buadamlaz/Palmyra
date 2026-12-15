mod error;
mod instance_lock;
mod migrate;
mod pool;
mod pragmas;
mod snapshot;
mod sql;
mod tx;

pub use error::{DbError, DbErrorKind};
pub use instance_lock::{InstanceId, InstanceLock, InstanceLockError, LockOrigin};
pub use migrate::{MigrationError, MigrationStatus, MIGRATOR};
#[cfg(test)]
pub use migrate::{
    DB_SCHEMA_AHEAD_OF_BINARY, STARTUP_MIGRATION_CHECKSUM_MISMATCH, STARTUP_MIGRATION_FAILED,
};
pub use pool::{DbOpenError, DbPools, DbShutdown, WriterCheck, DATABASE_FILE};
pub use snapshot::SnapshotReader;
pub use sql::composed_sql;
#[cfg(test)]
pub use tx::SLOW_WRITE_TX_THRESHOLD;
pub use tx::{ReadPool, WriteTx};

#[cfg(test)]
mod error_tests;
#[cfg(test)]
pub(crate) mod migrate_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tx_tests;
