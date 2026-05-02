use std::path::PathBuf;

use async_trait::async_trait;
use tokio::fs;

use super::store::{DeviceKeyStore, DeviceKeyStoreError};

/// File-backed `DeviceKeyStore` for development and testing.
///
/// The seed is stored as 32 raw bytes in a file at `key_path`.
///
/// TODO: Replace with OS Keychain / Android Keystore in production.
pub struct FileDeviceKeyStore {
    key_path: PathBuf,
}

impl FileDeviceKeyStore {
    pub fn new(key_path: impl Into<PathBuf>) -> Self {
        Self { key_path: key_path.into() }
    }

    /// Convenience: use `<app_data_dir>/device.key` as default path.
    pub fn default_path(app_data_dir: &std::path::Path) -> Self {
        Self::new(app_data_dir.join("device.key"))
    }
}

#[async_trait]
impl DeviceKeyStore for FileDeviceKeyStore {
    async fn load_seed(&self) -> Result<[u8; 32], DeviceKeyStoreError> {
        let bytes = fs::read(&self.key_path).await.map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                DeviceKeyStoreError::NotFound
            } else {
                DeviceKeyStoreError::Io(e.to_string())
            }
        })?;

        bytes
            .try_into()
            .map_err(|_| DeviceKeyStoreError::InvalidFormat)
    }

    async fn save_seed(&self, seed: &[u8; 32]) -> Result<(), DeviceKeyStoreError> {
        if let Some(parent) = self.key_path.parent() {
            fs::create_dir_all(parent)
                .await
                .map_err(|e| DeviceKeyStoreError::Io(e.to_string()))?;
        }
        fs::write(&self.key_path, seed)
            .await
            .map_err(|e| DeviceKeyStoreError::Io(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn save_and_load_roundtrip() {
        let dir = tempdir().unwrap();
        let store = FileDeviceKeyStore::new(dir.path().join("test.key"));
        let seed: [u8; 32] = [42u8; 32];
        store.save_seed(&seed).await.unwrap();
        let loaded = store.load_seed().await.unwrap();
        assert_eq!(seed, loaded);
    }

    #[tokio::test]
    async fn load_returns_not_found_when_missing() {
        let dir = tempdir().unwrap();
        let store = FileDeviceKeyStore::new(dir.path().join("missing.key"));
        assert!(matches!(
            store.load_seed().await,
            Err(DeviceKeyStoreError::NotFound)
        ));
    }
}
