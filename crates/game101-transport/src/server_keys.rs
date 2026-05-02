use std::collections::HashMap;
use std::path::PathBuf;

use ed25519_dalek::{SigningKey, VerifyingKey};
use thiserror::Error;

use crate::device_keys::compute_key_id;

#[derive(Debug, Error)]
pub enum ServerKeyError {
    #[error("server key file not found")]
    KeyFileNotFound,
    #[error("server key format invalid")]
    KeyFormatInvalid,
    #[error("unknown server key_id")]
    UnknownKeyId,
}

/// Config pointing to the server's active signing key and optional previous keys for rotation.
#[derive(Clone, Debug)]
pub struct ServerSigningConfig {
    pub key_id: String,
    pub private_key_path: PathBuf,
    pub public_key_path: PathBuf,
    /// Paths to previous public keys still accepted during rotation.
    pub previous_public_keys_path: Option<PathBuf>,
}

/// A loaded server signing key.
pub struct ServerSigningKey {
    pub key_id: String,
    pub signing_key: SigningKey,
}

impl ServerSigningKey {
    /// Wrap a `SigningKey`, deriving `key_id` from its verifying key.
    pub fn from_signing_key(signing_key: SigningKey) -> Self {
        let key_id = compute_key_id(signing_key.verifying_key().as_bytes());
        Self { key_id, signing_key }
    }

    pub fn verifying_key(&self) -> VerifyingKey {
        self.signing_key.verifying_key()
    }
}

/// Holds one or more server verifying keys to support in-flight key rotation.
/// Clients verify server envelopes against this set using `key_id` from the signature.
pub struct ServerPublicKeySet {
    pub active_key_id: String,
    pub keys: HashMap<String, VerifyingKey>,
}

impl ServerPublicKeySet {
    pub fn new(active_key_id: String, active_key: VerifyingKey) -> Self {
        let mut keys = HashMap::new();
        keys.insert(active_key_id.clone(), active_key);
        Self { active_key_id, keys }
    }

    /// Add a previous (grace-period) key.
    pub fn add_previous_key(&mut self, key_id: String, key: VerifyingKey) {
        self.keys.insert(key_id, key);
    }

    /// Look up a verifying key by `key_id`.
    pub fn get(&self, key_id: &str) -> Result<&VerifyingKey, ServerKeyError> {
        self.keys.get(key_id).ok_or(ServerKeyError::UnknownKeyId)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use rand_core::OsRng;

    fn new_signing_key() -> SigningKey {
        SigningKey::generate(&mut OsRng)
    }

    #[test]
    fn server_signing_key_id_matches_verifying_key() {
        let sk = new_signing_key();
        let server_key = ServerSigningKey::from_signing_key(sk.clone());
        let expected_id = compute_key_id(sk.verifying_key().as_bytes());
        assert_eq!(server_key.key_id, expected_id);
    }

    #[test]
    fn key_set_active_key_lookup() {
        let sk = new_signing_key();
        let vk = sk.verifying_key();
        let key_id = compute_key_id(vk.as_bytes());
        let set = ServerPublicKeySet::new(key_id.clone(), vk);

        assert!(set.get(&key_id).is_ok());
        assert!(matches!(set.get("unknown-id"), Err(ServerKeyError::UnknownKeyId)));
    }

    #[test]
    fn key_set_previous_key_lookup() {
        let active_sk = new_signing_key();
        let active_vk = active_sk.verifying_key();
        let active_id = compute_key_id(active_vk.as_bytes());

        let prev_sk = new_signing_key();
        let prev_vk = prev_sk.verifying_key();
        let prev_id = compute_key_id(prev_vk.as_bytes());

        let mut set = ServerPublicKeySet::new(active_id.clone(), active_vk);
        set.add_previous_key(prev_id.clone(), prev_vk);

        assert!(set.get(&active_id).is_ok());
        assert!(set.get(&prev_id).is_ok());
    }
}
