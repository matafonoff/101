use async_trait::async_trait;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DeviceKeyStoreError {
    #[error("key not found")]
    NotFound,
    #[error("store I/O error: {0}")]
    Io(String),
    #[error("key format invalid")]
    InvalidFormat,
}

/// Platform-agnostic storage trait for the device Ed25519 signing key.
///
/// Dev implementation: file-backed (`FileDeviceKeyStore`).
/// TODO: Production implementation should use OS secure storage (Keychain / Android Keystore).
#[async_trait]
pub trait DeviceKeyStore: Send + Sync {
    /// Load the raw 32-byte Ed25519 seed (private scalar), or return `NotFound`.
    async fn load_seed(&self) -> Result<[u8; 32], DeviceKeyStoreError>;
    /// Persist the raw 32-byte seed.
    async fn save_seed(&self, seed: &[u8; 32]) -> Result<(), DeviceKeyStoreError>;
}
