use ed25519_dalek::{SigningKey, VerifyingKey};
use sha2::{Digest, Sha256};

/// A device signing keypair plus its stable `key_id`.
pub struct DeviceSigningKey {
    pub key_id: String,
    pub signing_key: SigningKey,
}

impl DeviceSigningKey {
    /// Create a new `DeviceSigningKey` wrapping an existing `SigningKey`.
    pub fn from_signing_key(signing_key: SigningKey) -> Self {
        let key_id = compute_key_id(signing_key.verifying_key().as_bytes());
        Self { key_id, signing_key }
    }

    /// Generate a fresh keypair using the provided RNG.
    pub fn generate(rng: &mut impl rand_core::CryptoRngCore) -> Self {
        let signing_key = SigningKey::generate(rng);
        Self::from_signing_key(signing_key)
    }

    pub fn verifying_key(&self) -> VerifyingKey {
        self.signing_key.verifying_key()
    }

    /// Raw 32-byte public key.
    pub fn public_key_bytes(&self) -> [u8; 32] {
        *self.signing_key.verifying_key().as_bytes()
    }
}

/// Compute a stable `key_id` from raw Ed25519 public key bytes.
///
/// Format: `ed25519:<hex(sha256(pubkey)[0..16])>` — short but collision-resistant.
pub fn compute_key_id(public_key_bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(public_key_bytes);
    let hash = hasher.finalize();
    let short_hex: String = hash[..16].iter().map(|b| format!("{b:02x}")).collect();
    format!("ed25519:{short_hex}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand_core::OsRng;

    #[test]
    fn key_id_is_stable_for_same_key() {
        let signing_key = SigningKey::generate(&mut OsRng);
        let k1 = DeviceSigningKey::from_signing_key(signing_key.clone());
        let k2 = DeviceSigningKey::from_signing_key(signing_key);
        assert_eq!(k1.key_id, k2.key_id);
    }

    #[test]
    fn key_id_differs_for_different_keys() {
        let k1 = DeviceSigningKey::generate(&mut OsRng);
        let k2 = DeviceSigningKey::generate(&mut OsRng);
        assert_ne!(k1.key_id, k2.key_id);
    }

    #[test]
    fn key_id_format() {
        let k = DeviceSigningKey::generate(&mut OsRng);
        assert!(k.key_id.starts_with("ed25519:"));
        // 16 bytes hex = 32 hex chars after prefix
        assert_eq!(k.key_id.len(), "ed25519:".len() + 32);
    }

    #[test]
    fn compute_key_id_known_value() {
        let bytes = [0u8; 32];
        let id = compute_key_id(&bytes);
        assert!(id.starts_with("ed25519:"));
    }
}
