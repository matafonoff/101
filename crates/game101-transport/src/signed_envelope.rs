use ed25519_dalek::{Signature as DalekSig, Signer, SigningKey, Verifier, VerifyingKey};
use prost::Message;
use thiserror::Error;

use game101_protocol::game101::device_key::{Signature, SignatureAlgorithm};
use game101_protocol::{
    ClientEnvelope, ServerEnvelope, SignedClientEnvelope, SignedServerEnvelope,
};

#[derive(Debug, Error)]
pub enum EnvelopeSignError {
    #[error("envelope is missing")]
    MissingEnvelope,
    #[error("signature is missing")]
    MissingSignature,
    #[error("signature algorithm is unknown or unsupported")]
    UnknownAlgorithm,
    #[error("signature is invalid")]
    InvalidSignature,
    #[error("key_id is empty")]
    EmptyKeyId,
    #[error("encode error: {0}")]
    Encode(#[from] prost::EncodeError),
}

// ── Client → Server ───────────────────────────────────────────────────────────

/// Sign a `ClientEnvelope` with a device signing key.
///
/// Signing rule: sign the **encoded bytes** of the inner `ClientEnvelope`,
/// not the outer `SignedClientEnvelope`.
pub fn sign_client_envelope(
    envelope: ClientEnvelope,
    key_id: &str,
    signing_key: &SigningKey,
) -> Result<SignedClientEnvelope, EnvelopeSignError> {
    if key_id.is_empty() {
        return Err(EnvelopeSignError::EmptyKeyId);
    }
    let bytes = envelope.encode_to_vec();
    let dalek_sig: DalekSig = signing_key.sign(&bytes);
    Ok(SignedClientEnvelope {
        envelope: Some(envelope),
        signature: Some(Signature {
            key_id: key_id.to_owned(),
            algorithm: SignatureAlgorithm::Ed25519 as i32,
            value: dalek_sig.to_bytes().to_vec(),
        }),
    })
}

/// Verify a `SignedClientEnvelope` against a known verifying key.
///
/// Returns the inner `ClientEnvelope` if valid.
pub fn verify_client_envelope<'a>(
    signed: &'a SignedClientEnvelope,
    verifying_key: &VerifyingKey,
) -> Result<&'a ClientEnvelope, EnvelopeSignError> {
    let envelope = signed.envelope.as_ref().ok_or(EnvelopeSignError::MissingEnvelope)?;
    let sig = signed.signature.as_ref().ok_or(EnvelopeSignError::MissingSignature)?;

    let algorithm = SignatureAlgorithm::try_from(sig.algorithm)
        .unwrap_or(SignatureAlgorithm::Unspecified);
    if algorithm != SignatureAlgorithm::Ed25519 {
        return Err(EnvelopeSignError::UnknownAlgorithm);
    }

    let sig_bytes: [u8; 64] = sig.value.as_slice().try_into()
        .map_err(|_| EnvelopeSignError::InvalidSignature)?;
    let dalek_sig = DalekSig::from_bytes(&sig_bytes);

    let envelope_bytes = envelope.encode_to_vec();
    verifying_key
        .verify(&envelope_bytes, &dalek_sig)
        .map_err(|_| EnvelopeSignError::InvalidSignature)?;

    Ok(envelope)
}

// ── Server → Client ───────────────────────────────────────────────────────────

/// Sign a `ServerEnvelope` with the server signing key.
pub fn sign_server_envelope(
    envelope: ServerEnvelope,
    key_id: &str,
    signing_key: &SigningKey,
) -> Result<SignedServerEnvelope, EnvelopeSignError> {
    if key_id.is_empty() {
        return Err(EnvelopeSignError::EmptyKeyId);
    }
    let bytes = envelope.encode_to_vec();
    let dalek_sig: DalekSig = signing_key.sign(&bytes);
    Ok(SignedServerEnvelope {
        envelope: Some(envelope),
        signature: Some(Signature {
            key_id: key_id.to_owned(),
            algorithm: SignatureAlgorithm::Ed25519 as i32,
            value: dalek_sig.to_bytes().to_vec(),
        }),
    })
}

/// Verify a `SignedServerEnvelope` against a known server verifying key.
///
/// Returns the inner `ServerEnvelope` if valid.
pub fn verify_server_envelope<'a>(
    signed: &'a SignedServerEnvelope,
    verifying_key: &VerifyingKey,
) -> Result<&'a ServerEnvelope, EnvelopeSignError> {
    let envelope = signed.envelope.as_ref().ok_or(EnvelopeSignError::MissingEnvelope)?;
    let sig = signed.signature.as_ref().ok_or(EnvelopeSignError::MissingSignature)?;

    let algorithm = SignatureAlgorithm::try_from(sig.algorithm)
        .unwrap_or(SignatureAlgorithm::Unspecified);
    if algorithm != SignatureAlgorithm::Ed25519 {
        return Err(EnvelopeSignError::UnknownAlgorithm);
    }

    let sig_bytes: [u8; 64] = sig.value.as_slice().try_into()
        .map_err(|_| EnvelopeSignError::InvalidSignature)?;
    let dalek_sig = DalekSig::from_bytes(&sig_bytes);

    let envelope_bytes = envelope.encode_to_vec();
    verifying_key
        .verify(&envelope_bytes, &dalek_sig)
        .map_err(|_| EnvelopeSignError::InvalidSignature)?;

    Ok(envelope)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use rand_core::OsRng;

    fn new_signing_key() -> SigningKey {
        SigningKey::generate(&mut OsRng)
    }

    fn client_env(seq: u64) -> ClientEnvelope {
        ClientEnvelope {
            request_id: "req-1".into(),
            session_id: "sess-1".into(),
            sequence: seq,
            client_time_ms: 1000,
            key_id: "ed25519:test".into(),
            payload: None,
        }
    }

    fn server_env(seq: u64) -> ServerEnvelope {
        ServerEnvelope {
            request_id: "req-1".into(),
            session_id: "sess-1".into(),
            sequence: seq,
            server_time_ms: 2000,
            key_id: "ed25519:srv".into(),
            payload: None,
        }
    }

    #[test]
    fn valid_client_envelope_verifies() {
        let sk = new_signing_key();
        let signed = sign_client_envelope(client_env(1), "ed25519:k1", &sk).unwrap();
        let result = verify_client_envelope(&signed, &sk.verifying_key());
        assert!(result.is_ok());
        assert_eq!(result.unwrap().sequence, 1);
    }

    #[test]
    fn modified_envelope_fails_verification() {
        let sk = new_signing_key();
        let mut signed = sign_client_envelope(client_env(1), "ed25519:k1", &sk).unwrap();
        // Tamper with sequence
        signed.envelope.as_mut().unwrap().sequence = 999;
        assert!(matches!(
            verify_client_envelope(&signed, &sk.verifying_key()),
            Err(EnvelopeSignError::InvalidSignature)
        ));
    }

    #[test]
    fn modified_signature_fails_verification() {
        let sk = new_signing_key();
        let mut signed = sign_client_envelope(client_env(1), "ed25519:k1", &sk).unwrap();
        signed.signature.as_mut().unwrap().value[0] ^= 0xFF;
        assert!(matches!(
            verify_client_envelope(&signed, &sk.verifying_key()),
            Err(EnvelopeSignError::InvalidSignature)
        ));
    }

    #[test]
    fn wrong_public_key_fails_verification() {
        let sk = new_signing_key();
        let other_sk = new_signing_key();
        let signed = sign_client_envelope(client_env(1), "ed25519:k1", &sk).unwrap();
        assert!(matches!(
            verify_client_envelope(&signed, &other_sk.verifying_key()),
            Err(EnvelopeSignError::InvalidSignature)
        ));
    }

    #[test]
    fn unknown_algorithm_rejected() {
        let sk = new_signing_key();
        let mut signed = sign_client_envelope(client_env(1), "ed25519:k1", &sk).unwrap();
        signed.signature.as_mut().unwrap().algorithm = 99;
        assert!(matches!(
            verify_client_envelope(&signed, &sk.verifying_key()),
            Err(EnvelopeSignError::UnknownAlgorithm)
        ));
    }

    #[test]
    fn missing_signature_rejected() {
        let sk = new_signing_key();
        let mut signed = sign_client_envelope(client_env(1), "ed25519:k1", &sk).unwrap();
        signed.signature = None;
        assert!(matches!(
            verify_client_envelope(&signed, &sk.verifying_key()),
            Err(EnvelopeSignError::MissingSignature)
        ));
    }

    #[test]
    fn missing_envelope_rejected() {
        let sk = new_signing_key();
        let mut signed = sign_client_envelope(client_env(1), "ed25519:k1", &sk).unwrap();
        signed.envelope = None;
        assert!(matches!(
            verify_client_envelope(&signed, &sk.verifying_key()),
            Err(EnvelopeSignError::MissingEnvelope)
        ));
    }

    #[test]
    fn valid_server_envelope_verifies() {
        let sk = new_signing_key();
        let signed = sign_server_envelope(server_env(5), "ed25519:srv", &sk).unwrap();
        let result = verify_server_envelope(&signed, &sk.verifying_key());
        assert!(result.is_ok());
        assert_eq!(result.unwrap().sequence, 5);
    }

    #[test]
    fn invalid_server_signature_rejected() {
        let sk = new_signing_key();
        let other_sk = new_signing_key();
        let signed = sign_server_envelope(server_env(5), "ed25519:srv", &sk).unwrap();
        assert!(matches!(
            verify_server_envelope(&signed, &other_sk.verifying_key()),
            Err(EnvelopeSignError::InvalidSignature)
        ));
    }
}
