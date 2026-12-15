use std::os::fd::AsFd;

use super::LocalProvider;
use crate::storage::provider::{CapacityReport, LocalStorageDescriptor, StorageDescriptor};
use crate::storage::ProviderKind;

impl LocalProvider {
    pub fn capacity(&self) -> CapacityReport {
        match self.ops.filesystem_stats(self.objects.as_fd()) {
            Ok(capacity) => CapacityReport::Available(capacity),
            Err(error) => {
                tracing::warn!(
                    errno = error.raw_os_error(),
                    error_kind = %error.kind(),
                    "the storage capacity figure is unavailable; the filesystem reported an error"
                );
                CapacityReport::Unavailable
            }
        }
    }

    pub fn describe(&self) -> StorageDescriptor {
        StorageDescriptor {
            provider: ProviderKind::Local,
            local: Some(LocalStorageDescriptor {
                capacity: self.capacity(),
            }),
        }
    }
}
