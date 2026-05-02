use ed25519_dalek::SigningKey;
use rand_core::OsRng;
use thiserror::Error;

use game101_transport::device_keys::DeviceSigningKey;

use super::store::{DeviceKeyStore, DeviceKeyStoreError};

#[derive(Debug, Error)]
pub enum DeviceKeyManagerError {
    #[error("store error: {0}")]
    Store(#[from] DeviceKeyStoreError),
}

/// Manages the lifecycle of the device signing keypair.
///
/// On first run, generates a new keypair and persists the seed via the store.
/// On subsequent runs, loads the seed from the store.
pub struct DeviceKeyManager {
    store: Box<dyn DeviceKeyStore>,
}

impl DeviceKeyManager {
    pub fn new(store: impl DeviceKeyStore + 'static) -> Self {
        Self { store: Box::new(store) }
    }

    /// Load an existing keypair, or generate + persist a new one if none exists.
    pub async fn load_or_create(&self) -> Result<DeviceSigningKey, DeviceKeyManagerError> {
        match self.store.load_seed().await {
            Ok(seed) => {
                let signing_key = SigningKey::from_bytes(&seed);
                Ok(DeviceSigningKey::from_signing_key(signing_key))
            }
            Err(DeviceKeyStoreError::NotFound) => {
                let key = DeviceSigningKey::generate(&mut OsRng);
                let seed = key.signing_key.to_bytes();
                self.store.save_seed(&seed).await?;
                Ok(key)
            }
            Err(e) => Err(DeviceKeyManagerError::Store(e)),
        }
    }
}
