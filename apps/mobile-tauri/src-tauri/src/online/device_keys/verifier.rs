use thiserror::Error;

use game101_protocol::{ServerEnvelope, SignedServerEnvelope};
use game101_transport::{
    server_keys::ServerPublicKeySet,
    signed_envelope::{verify_server_envelope, EnvelopeSignError},
};

#[derive(Debug, Error)]
pub enum ServerVerifierError {
    #[error("signature verification failed: {0}")]
    Sign(#[from] EnvelopeSignError),
    #[error("server key not found for key_id: {0}")]
    UnknownKey(String),
    #[error("signed envelope has no inner envelope")]
    MissingEnvelope,
    #[error("signed envelope has no signature")]
    MissingSignature,
}

/// Verifies incoming `SignedServerEnvelope` messages using the server's public key set.
///
/// Angular and other UI layers never touch server keys; they only receive plain
/// `ServerEnvelope` values forwarded from Tauri after verification here.
pub struct ServerEnvelopeVerifier {
    key_set: ServerPublicKeySet,
}

impl ServerEnvelopeVerifier {
    pub fn new(key_set: ServerPublicKeySet) -> Self {
        Self { key_set }
    }

    /// Verify a `SignedServerEnvelope` and return the inner `ServerEnvelope`.
    pub fn verify<'a>(
        &self,
        signed: &'a SignedServerEnvelope,
    ) -> Result<&'a ServerEnvelope, ServerVerifierError> {
        let sig = signed
            .signature
            .as_ref()
            .ok_or(ServerVerifierError::MissingSignature)?;

        let verifying_key = self
            .key_set
            .get(&sig.key_id)
            .map_err(|_| ServerVerifierError::UnknownKey(sig.key_id.clone()))?;

        let inner = verify_server_envelope(signed, verifying_key)?;
        Ok(inner)
    }
}
