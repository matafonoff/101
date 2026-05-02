use thiserror::Error;

use game101_protocol::{ClientEnvelope, SignedClientEnvelope};
use game101_transport::{
    device_keys::DeviceSigningKey,
    signed_envelope::{sign_client_envelope, EnvelopeSignError},
};

#[derive(Debug, Error)]
pub enum ClientSignerError {
    #[error("signing failed: {0}")]
    Sign(#[from] EnvelopeSignError),
}

/// Thin wrapper that signs `ClientEnvelope` messages with the device signing key.
///
/// Angular and other UI layers never touch signing keys; they only pass plain
/// `ClientEnvelope` values to the Tauri backend, which then signs them here
/// before putting them on the wire.
pub struct ClientEnvelopeSigner {
    key: DeviceSigningKey,
}

impl ClientEnvelopeSigner {
    pub fn new(key: DeviceSigningKey) -> Self {
        Self { key }
    }

    pub fn key_id(&self) -> &str {
        &self.key.key_id
    }

    /// Sign a `ClientEnvelope` and produce the wire-ready `SignedClientEnvelope`.
    pub fn sign(
        &self,
        envelope: ClientEnvelope,
    ) -> Result<SignedClientEnvelope, ClientSignerError> {
        Ok(sign_client_envelope(envelope, &self.key.key_id, &self.key.signing_key)?)
    }
}
