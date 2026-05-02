pub mod device_keys;
pub mod keys;
pub mod replay;
pub mod security;
pub mod server_keys;
pub mod signed_envelope;
pub mod transport;
pub mod zenoh_adapter;
mod tests;

pub use device_keys::{compute_key_id, DeviceSigningKey};
pub use keys::{HEALTH_QUERYABLE, RPC_QUERYABLE};
pub use replay::{ReplayError, ReplayGuard, ReplayProtectionConfig, SessionSecurityState};
pub use security::{
    RuntimeEnvironment, SecureTransportConfig, SecureTransportMode, SecurityConfigError,
};
pub use server_keys::{ServerKeyError, ServerPublicKeySet, ServerSigningConfig, ServerSigningKey};
pub use signed_envelope::{
    sign_client_envelope, sign_server_envelope, verify_client_envelope, verify_server_envelope,
    EnvelopeSignError,
};
pub use transport::{
    ConnectOptions, DisconnectReason, GameTransport, ReconnectPolicy, TransportError,
    TransportEvent, TransportKind, TransportSelector, TransportStatus, TransportTopic,
};
pub use zenoh_adapter::{
    decode_server_envelope, encode_client_envelope, ZenohClientConfig, ZenohTransportAdapter,
};
