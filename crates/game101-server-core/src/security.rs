use async_trait::async_trait;
use thiserror::Error;

use game101_protocol::{
    ClientEnvelope, ServerEnvelope, SignedClientEnvelope, SignedServerEnvelope,
};
use game101_transport::{
    replay::{ReplayError, ReplayGuard, ReplayProtectionConfig, SessionSecurityState},
    server_keys::{ServerPublicKeySet, ServerSigningKey},
    signed_envelope::{self, EnvelopeSignError},
};

use crate::storage::{DeviceKeyRecord, DeviceKeyStatus};

// ── Error ──────────────────────────────────────────────────────────────────────

#[derive(Debug, Error)]
pub enum SecurityServiceError {
    #[error("signature verification failed: {0}")]
    SignatureError(#[from] EnvelopeSignError),
    #[error("replay protection rejected message: {0}")]
    ReplayError(#[from] ReplayError),
    #[error("key_id not found for session")]
    KeyNotFound,
    #[error("device key lookup failed: {0}")]
    KeyLookupFailed(String),
}

// ── DeviceKeyLookup trait ─────────────────────────────────────────────────────

/// Abstraction over the device key repository; implemented by `PgDeviceKeyRepository`.
#[async_trait]
pub trait DeviceKeyLookup: Send + Sync {
    async fn find_by_key_id(
        &self,
        key_id: &str,
    ) -> Result<Option<DeviceKeyRecord>, SecurityServiceError>;
}

// ── ClientEnvelopeVerifier ────────────────────────────────────────────────────

/// Verifies an incoming `SignedClientEnvelope`:
///  1. Look up the verifying key from the repository by `key_id`.
///  2. Verify the Ed25519 signature.
///  3. Apply replay protection (timestamp window, request_id, sequence).
pub struct ClientEnvelopeVerifier {
    replay_guard: ReplayGuard,
}

impl ClientEnvelopeVerifier {
    pub fn new(config: ReplayProtectionConfig) -> Self {
        Self {
            replay_guard: ReplayGuard::new(config),
        }
    }

    /// Full pipeline: key lookup → signature verify → replay protect.
    /// `server_now_ms` should be `SystemTime::UNIX_EPOCH.elapsed().unwrap().as_millis() as i64`.
    pub async fn verify<'a>(
        &mut self,
        signed: &'a SignedClientEnvelope,
        lookup: &dyn DeviceKeyLookup,
        session: &mut SessionSecurityState,
        server_now_ms: i64,
    ) -> Result<&'a ClientEnvelope, SecurityServiceError> {
        // 1. Resolve key_id — prefer the one in the signature; fall back to envelope.
        let sig = signed
            .signature
            .as_ref()
            .ok_or(EnvelopeSignError::MissingSignature)?;
        let envelope = signed
            .envelope
            .as_ref()
            .ok_or(EnvelopeSignError::MissingEnvelope)?;

        let key_id = if !sig.key_id.is_empty() {
            &sig.key_id
        } else {
            &envelope.key_id
        };

        // 2. Load verifying key.
        let record = lookup
            .find_by_key_id(key_id)
            .await?
            .ok_or(SecurityServiceError::KeyNotFound)?;

        if record.status == DeviceKeyStatus::Revoked {
            return Err(SecurityServiceError::KeyLookupFailed("key is revoked".into()));
        }

        let verifying_key =
            ed25519_dalek::VerifyingKey::from_bytes(
                record
                    .public_key
                    .as_slice()
                    .try_into()
                    .map_err(|_| SecurityServiceError::KeyLookupFailed(
                        "invalid key bytes length".into(),
                    ))?,
            )
            .map_err(|_| {
                SecurityServiceError::KeyLookupFailed("key bytes are not valid Ed25519".into())
            })?;

        // 3. Verify signature.
        let inner = signed_envelope::verify_client_envelope(signed, &verifying_key)?;

        // 4. Replay: timestamp.
        self.replay_guard.check_timestamp(inner.client_time_ms, server_now_ms)?;
        // 5. Replay: request_id uniqueness.
        self.replay_guard.check_request_id(&inner.request_id, server_now_ms)?;
        // 6. Replay: monotonic sequence.
        self.replay_guard.check_and_advance_sequence(inner.sequence, session)?;

        Ok(inner)
    }
}

// ── ServerEnvelopeSigner ──────────────────────────────────────────────────────

/// Wraps a server signing key and produces `SignedServerEnvelope` replies.
pub struct ServerEnvelopeSigner {
    key: ServerSigningKey,
}

impl ServerEnvelopeSigner {
    pub fn new(key: ServerSigningKey) -> Self {
        Self { key }
    }

    pub fn sign(&self, envelope: ServerEnvelope) -> Result<SignedServerEnvelope, SecurityServiceError> {
        signed_envelope::sign_server_envelope(envelope, &self.key.key_id, &self.key.signing_key)
            .map_err(SecurityServiceError::SignatureError)
    }
}

// ── ReplayProtectionService ───────────────────────────────────────────────────

/// Thin server-wide façade tying config + replay guard together.
pub struct ReplayProtectionService {
    pub config: ReplayProtectionConfig,
    pub guard: ReplayGuard,
}

impl ReplayProtectionService {
    pub fn new(config: ReplayProtectionConfig) -> Self {
        let guard = ReplayGuard::new(config.clone());
        Self { config, guard }
    }
}

// ── SecurityService ───────────────────────────────────────────────────────────

/// Aggregates verifier, signer, and replay service for use by gateway handlers.
pub struct SecurityService {
    pub verifier: ClientEnvelopeVerifier,
    pub signer: ServerEnvelopeSigner,
    pub replay: ReplayProtectionService,
    pub server_key_set: ServerPublicKeySet,
}

impl SecurityService {
    pub fn new(
        signing_key: ServerSigningKey,
        replay_config: ReplayProtectionConfig,
    ) -> Self {
        let active_key_id = signing_key.key_id.clone();
        let active_vk = signing_key.verifying_key();
        Self {
            verifier: ClientEnvelopeVerifier::new(replay_config.clone()),
            signer: ServerEnvelopeSigner::new(signing_key),
            replay: ReplayProtectionService::new(replay_config),
            server_key_set: ServerPublicKeySet::new(active_key_id, active_vk),
        }
    }
}
