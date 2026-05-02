# Stage 03.5–03.6 — Secure Transport, Signed Envelopes, and Key Rotation

## Placement in roadmap

Insert this stage between:

```text
03_transport_abstraction_and_zenoh_adapter.md
03_5_secure_transport_and_signed_envelopes.md   <-- this file
04_server_config_startup_and_health.md
```

## Goal

Add a security layer for online Game 101 communication between:

```text
Mobile Tauri Rust client
  ↕
Zenoh transport
  ↕
Game101 Rust Backend
```

This stage covers:

- transport encryption;
- server certificate validation;
- optional mTLS;
- signed protobuf envelopes;
- replay protection;
- session-bound message sequencing;
- device keys;
- server signing keys;
- key rotation;
- clear production/dev security modes.

The goal is to make the transport safe before implementing room/game server logic.

## Security model

Transport security and message security are separate layers.

```text
TLS / mTLS:
  protects the channel

Signed envelopes:
  protect every protocol message

Sequence / request_id / timestamp:
  protect against replay and reorder

Session / authorization:
  define who is allowed to do what
```

Do not rely on only one of these mechanisms.

## Main decisions

Use:

```text
TLS 1.3 for transport encryption
protobuf for binary protocol
Ed25519 for message signatures
request_id for deduplication
sequence for monotonic session ordering
timestamp window for stale-message rejection
key_id for key lookup and rotation
```

Do not implement:

```text
custom encryption
custom key exchange
custom TLS
end-to-end encryption over TLS
Signal-like protocol
HSM/KMS integration in MVP
```

## Non-goals

Do not implement in this stage:

- users/auth business flow beyond key/session primitives;
- room creation;
- game logic;
- matchmaking;
- wallet/stakes;
- moderation;
- Bluetooth;
- custom cryptography.

This stage only prepares secure communication primitives.

---

# Part 1 — Secure Transport

## Transport decision

Use Zenoh as the transport layer and configure it for secure operation.

Supported modes:

```rust
pub enum SecureTransportMode {
    PlaintextDevOnly,
    TlsServerAuth,
    MutualTls,
}
```

Production default:

```text
TlsServerAuth
```

Hardened mode:

```text
MutualTls
```

Local development:

```text
PlaintextDevOnly or self-signed TLS/mTLS
```

## Important separation

Do not leak Zenoh or TLS details into:

- game core;
- room actor;
- repositories;
- Angular components;
- protobuf business handlers.

Only transport/gateway layers should know about Zenoh/TLS.

## Secure transport config

Create in:

```text
/crates/game101-transport/src/security.rs
```

```rust
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SecureTransportMode {
    PlaintextDevOnly,
    TlsServerAuth,
    MutualTls,
}

#[derive(Clone, Debug)]
pub struct SecureTransportConfig {
    pub mode: SecureTransportMode,
    pub environment: RuntimeEnvironment,
    pub server_name: Option<String>,
    pub ca_certificate_path: Option<PathBuf>,
    pub client_certificate_path: Option<PathBuf>,
    pub client_private_key_path: Option<PathBuf>,
    pub server_certificate_path: Option<PathBuf>,
    pub server_private_key_path: Option<PathBuf>,
    pub require_client_certificate: bool,
    pub allow_insecure_plaintext: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuntimeEnvironment {
    Development,
    Test,
    Staging,
    Production,
}
```

## Validation rules

Implement:

```rust
impl SecureTransportConfig {
    pub fn validate_client(&self) -> Result<(), SecurityConfigError>;
    pub fn validate_server(&self) -> Result<(), SecurityConfigError>;
}
```

Rules:

```text
Production:
  plaintext is forbidden
  allow_insecure_plaintext must be false

TlsServerAuth client:
  server_name is required
  CA path or system roots mode must be configured

MutualTls client:
  server_name is required
  CA path is required
  client certificate is required
  client private key is required

TlsServerAuth server:
  server certificate is required
  server private key is required

MutualTls server:
  server certificate is required
  server private key is required
  client certificate verification must be enabled
```

## Error type

```rust
#[derive(thiserror::Error, Debug)]
pub enum SecurityConfigError {
    #[error("plaintext transport is forbidden in production")]
    PlaintextTransportForbidden,

    #[error("server name is required for TLS")]
    MissingServerName,

    #[error("CA certificate is required for this TLS mode")]
    MissingCaCertificate,

    #[error("client certificate is required for mTLS")]
    MissingClientCertificate,

    #[error("client private key is required for mTLS")]
    MissingClientPrivateKey,

    #[error("server certificate is required for TLS")]
    MissingServerCertificate,

    #[error("server private key is required for TLS")]
    MissingServerPrivateKey,

    #[error("client certificate verification must be enabled for mTLS server mode")]
    ClientCertificateVerificationRequired,
}
```

Do not include private key content in any error.

## Environment variables

Client and server common:

```text
GAME101_ENV=development|test|staging|production
GAME101_TRANSPORT_SECURITY=plaintext-dev|tls|mtls
GAME101_TRANSPORT_ALLOW_INSECURE_PLAINTEXT=false
GAME101_TLS_SERVER_NAME=api.game101.example
GAME101_TLS_CA_CERT=/path/to/ca.pem
```

Client:

```text
GAME101_TLS_CLIENT_CERT=/path/to/client-cert.pem
GAME101_TLS_CLIENT_KEY=/path/to/client-key.pem
```

Server:

```text
GAME101_TLS_SERVER_CERT=/path/to/server-cert.pem
GAME101_TLS_SERVER_KEY=/path/to/server-key.pem
GAME101_TLS_REQUIRE_CLIENT_CERT=true
```

## Zenoh config templates

Create:

```text
/config/zenoh/dev.plaintext.template.json5
/config/zenoh/client.tls.template.json5
/config/zenoh/client.mtls.template.json5
/config/zenoh/server.tls.template.json5
/config/zenoh/server.mtls.template.json5
```

Do not commit real private keys.

## Development certificates

Create scripts:

```text
/scripts/dev-generate-certs.sh
/scripts/dev-generate-certs.ps1
```

Generated output:

```text
/.dev-certs/game101-dev-ca.pem
/.dev-certs/server-cert.pem
/.dev-certs/server-key.pem
/.dev-certs/client-cert.pem
/.dev-certs/client-key.pem
```

Add to `.gitignore`:

```text
.dev-certs/
*.key
```

## Mobile certificate note

For development:
- certs may be loaded from dev files.

For production:
- client private keys must be stored in OS secure storage/keychain.
- do not store production private keys in app assets.

Add TODO:

```text
Production client certificates and device signing keys must be stored in OS secure storage/keychain.
```

---

# Part 2 — Signed Protobuf Envelopes

## Goal

Every protocol message must be signed.

This includes:

```text
client -> server requests
server -> client replies
server -> client pub/sub events
```

Unsigned messages must be rejected.

## Protobuf changes

Update:

```text
/proto/game101/envelope.proto
```

Add:

```proto
syntax = "proto3";

package game101.v1;

message SignedClientEnvelope {
  ClientEnvelope envelope = 1;
  Signature signature = 2;
}

message SignedServerEnvelope {
  ServerEnvelope envelope = 1;
  Signature signature = 2;
}

message Signature {
  string key_id = 1;
  SignatureAlgorithm algorithm = 2;
  bytes value = 3;
}

enum SignatureAlgorithm {
  SIGNATURE_ALGORITHM_UNSPECIFIED = 0;
  SIGNATURE_ALGORITHM_ED25519 = 1;
}
```

Update `ClientEnvelope`:

```proto
message ClientEnvelope {
  string request_id = 1;
  string session_id = 2;
  uint64 sequence = 3;
  int64 client_time_ms = 4;
  string key_id = 5;

  oneof payload {
    AuthRequest auth = 10;
    CreateRoomRequest create_room = 20;
    JoinRoomRequest join_room = 21;
    LeaveRoomRequest leave_room = 22;
    SubscribeRoomRequest subscribe_room = 23;
    GameCommandRequest game_command = 30;
    SearchUsersRequest search_users = 40;
    SendFriendRequest send_friend_request = 41;
    RespondFriendRequest respond_friend_request = 42;
    GetFriendsRequest get_friends = 43;
    HeartbeatRequest heartbeat = 90;
    ResumeSessionRequest resume_session = 91;
  }
}
```

Update `ServerEnvelope`:

```proto
message ServerEnvelope {
  string request_id = 1;
  string session_id = 2;
  uint64 sequence = 3;
  int64 server_time_ms = 4;
  string key_id = 5;

  oneof payload {
    AuthResponse auth = 10;
    RoomSnapshot room_snapshot = 20;
    RoomEvent room_event = 21;
    GameEventBatch game_events = 30;
    SearchUsersResponse search_users = 40;
    FriendListResponse friend_list = 41;
    HeartbeatResponse heartbeat = 90;
    ResumeSessionResponse resume_session = 91;
    ErrorResponse error = 100;
  }
}
```

## Signing rule

Sign the serialized `ClientEnvelope` or `ServerEnvelope`.

Do not sign `SignedClientEnvelope` including its own signature.

Pseudo-flow:

```rust
let envelope_bytes = envelope.encode_to_vec();
let signature = signing_key.sign(&envelope_bytes);
let signed = SignedClientEnvelope {
    envelope: Some(envelope),
    signature: Some(signature),
};
```

Verification:

```rust
let envelope_bytes = envelope.encode_to_vec();
verify(public_key, envelope_bytes, signature.value)?;
```

## Canonical encoding note

Protobuf encoding must be stable for the same in-memory message before signing/verifying.

Rule:
- sign the exact encoded bytes produced by the local prost encoder;
- verify by re-encoding the decoded envelope using the same generated schema.

Do not mutate envelope between decoding and verification.

## Signature algorithm

Use:

```text
Ed25519
```

Suggested Rust crate:

```toml
ed25519-dalek = "2"
rand_core = "0.6"
```

If the project already uses another audited Ed25519 crate, use it consistently.

---

# Part 3 — Device Keys

## Concept

Each client device has its own signing keypair.

```text
private key:
  stored on device
  never sent to server

public key:
  registered on server
  linked to user/device
```

## Device key lifecycle

Initial MVP:

```text
1. Client creates device Ed25519 keypair.
2. Client stores private key locally.
3. Client sends public key during auth/registration.
4. Server stores public key with key_id.
5. Client signs future messages with this key.
```

## Mobile storage

For development:
- file storage is acceptable if clearly marked dev-only.

For production:
- use OS secure storage/keychain.

In Tauri mobile:
- add an abstraction:

```rust
#[async_trait::async_trait]
pub trait DeviceKeyStore: Send + Sync {
    async fn load_device_key(&self) -> Result<Option<DeviceSigningKey>, DeviceKeyStoreError>;
    async fn save_device_key(&self, key: &DeviceSigningKey) -> Result<(), DeviceKeyStoreError>;
    async fn delete_device_key(&self, key_id: &str) -> Result<(), DeviceKeyStoreError>;
}
```

Implement dev file-backed store first.

Add TODO for production secure storage.

## key_id format

Use stable generated key ID.

Options:

```text
kid_<base32/hex random>
```

or fingerprint:

```text
kid_<sha256(public_key) shortened>
```

Prefer fingerprint-based:

```rust
key_id = "ed25519:" + base64url(sha256(public_key)[0..16])
```

## Database table

Add migration:

```sql
create table user_device_keys (
  id uuid primary key,
  user_id uuid not null references users(id) on delete cascade,
  key_id text not null unique,
  public_key bytea not null,
  algorithm text not null check (algorithm in ('ed25519')),
  status text not null check (status in ('active', 'rotating', 'rotated', 'revoked')),
  created_at timestamptz not null default now(),
  last_used_at timestamptz null,
  rotated_at timestamptz null,
  revoked_at timestamptz null
);

create index ix_user_device_keys_user_id on user_device_keys(user_id);
create index ix_user_device_keys_status on user_device_keys(status);
```

## Repository

Add:

```rust
#[async_trait::async_trait]
pub trait DeviceKeyRepository {
    async fn create_device_key(&self, key: NewDeviceKey) -> Result<DeviceKeyRecord, RepositoryError>;
    async fn get_by_key_id(&self, key_id: &str) -> Result<Option<DeviceKeyRecord>, RepositoryError>;
    async fn list_active_by_user(&self, user_id: UserId) -> Result<Vec<DeviceKeyRecord>, RepositoryError>;
    async fn mark_last_used(&self, key_id: &str) -> Result<(), RepositoryError>;
    async fn update_status(&self, key_id: &str, status: DeviceKeyStatus) -> Result<(), RepositoryError>;
}
```

---

# Part 4 — Server Signing Keys

## Goal

Clients must verify server replies and pub/sub events.

The server must sign every `ServerEnvelope`.

## Server key config

Add:

```rust
pub struct ServerSigningConfig {
    pub key_id: String,
    pub private_key_path: PathBuf,
    pub public_key_path: PathBuf,
    pub previous_public_keys_path: Option<PathBuf>,
}
```

## Server public key distribution

MVP options:

1. Pin server public key in the app config.
2. Fetch server public key over TLS during bootstrap.
3. Use TLS + pinned CA + server key endpoint.

For MVP, use:

```text
server public signing key pinned in app config/dev config
```

Production can later add remote key discovery with pinning.

## Server key rotation

Support multiple valid server public keys on the client:

```rust
pub struct ServerPublicKeySet {
    pub active_key_id: String,
    pub keys: HashMap<String, VerifyingKey>,
}
```

Verification:
- use `signature.key_id`;
- find key;
- verify envelope;
- reject unknown key_id.

---

# Part 5 — Replay Protection

## Client request validation pipeline

Every client request must pass:

```text
1. protobuf decode;
2. signed envelope structure validation;
3. session validation;
4. key lookup by key_id;
5. key status check;
6. signature verification;
7. timestamp window validation;
8. request_id replay check;
9. sequence monotonic check;
10. application-level authorization;
11. business handler.
```

## Replay rules

Add config:

```rust
pub struct ReplayProtectionConfig {
    pub timestamp_window_seconds: i64,
    pub request_id_cache_size: usize,
    pub request_id_ttl_seconds: u64,
}
```

Default:

```text
timestamp_window_seconds = 60
request_id_cache_size = 10_000
request_id_ttl_seconds = 300
```

## Session sequence state

Need storage:

```rust
pub struct SessionSecurityState {
    pub session_id: SessionId,
    pub user_id: UserId,
    pub key_id: String,
    pub last_client_sequence: u64,
    pub last_server_sequence: u64,
}
```

In Redis mode:

```text
game101:session:{session_id}:security
game101:session:{session_id}:seen_request_ids
```

In standalone mode:
- keep in memory.

## Sequence check

For client messages:

```text
sequence must be greater than last_client_sequence
```

If valid:
- accept;
- update last_client_sequence.

If invalid:
- reject with `ERROR_CODE_REPLAY_DETECTED` or `ERROR_CODE_CONFLICT`.

## request_id check

`request_id` must be unique within TTL.

If repeated:
- return previous response if cached;
- or reject as replay.

MVP:
- reject as replay.

## Timestamp check

Reject if:

```text
abs(server_now_ms - client_time_ms) > timestamp_window
```

For mobile clock drift, allow a pragmatic window:

```text
±120 seconds
```

Tune later.

## Pub/sub event replay

Server events include:

```text
room_revision
server_sequence
server_time_ms
```

Client must:
- reject server event with invalid signature;
- ignore already applied room revision;
- request snapshot if revision gap is detected.

---

# Part 6 — Key Rotation

## Device key statuses

```rust
pub enum DeviceKeyStatus {
    Active,
    Rotating,
    Rotated,
    Revoked,
}
```

## MVP rotation

Implement:

```text
create new key
register new public key
server marks old key as rotating
client starts signing with new key
after grace period old key becomes rotated/revoked
```

## API

Add protobuf:

```proto
message RegisterDeviceKeyRequest {
  bytes public_key = 1;
  SignatureAlgorithm algorithm = 2;
}

message RegisterDeviceKeyResponse {
  string key_id = 1;
}

message RotateDeviceKeyRequest {
  string old_key_id = 1;
  bytes new_public_key = 2;
  SignatureAlgorithm algorithm = 3;
}

message RotateDeviceKeyResponse {
  string new_key_id = 1;
  int64 old_key_valid_until_ms = 2;
}

message RevokeDeviceKeyRequest {
  string key_id = 1;
}

message RevokeDeviceKeyResponse {}
```

Add to `ClientEnvelope` payload.

## Rotation grace period

Config:

```rust
pub struct KeyRotationConfig {
    pub old_key_grace_period_seconds: u64,
}
```

Default:

```text
86400 seconds
```

## Validation during rotation

Accepted:

```text
active key
rotating key within grace period
```

Rejected:

```text
rotated key
revoked key
unknown key
rotating key after grace period
```

## Server key rotation

For server signing keys:

```text
server publishes new active key_id
client has old + new public keys during transition
server signs with new key after rollout
old server key removed after transition
```

MVP:
- support multiple server public keys on client.
- operational rotation can be manual.

---

# Part 7 — Protocol Error Codes

Add error codes:

```proto
enum ErrorCode {
  ERROR_CODE_UNSPECIFIED = 0;
  ERROR_CODE_UNAUTHORIZED = 1;
  ERROR_CODE_FORBIDDEN = 2;
  ERROR_CODE_NOT_FOUND = 3;
  ERROR_CODE_CONFLICT = 4;
  ERROR_CODE_INVALID_COMMAND = 5;
  ERROR_CODE_INVALID_PHASE = 6;
  ERROR_CODE_ROOM_FULL = 7;
  ERROR_CODE_RATE_LIMITED = 8;

  ERROR_CODE_INVALID_SIGNATURE = 20;
  ERROR_CODE_UNKNOWN_KEY = 21;
  ERROR_CODE_REVOKED_KEY = 22;
  ERROR_CODE_REPLAY_DETECTED = 23;
  ERROR_CODE_STALE_TIMESTAMP = 24;
  ERROR_CODE_SEQUENCE_CONFLICT = 25;
  ERROR_CODE_INSECURE_TRANSPORT_FORBIDDEN = 26;

  ERROR_CODE_INTERNAL = 100;
}
```

## Error response rule

Even error responses from server must be signed if possible.

If client signature cannot be validated because key is unknown:
- server may return unsigned error only during bootstrap/auth path;
- otherwise prefer signed error with server key.

---

# Part 8 — Implementation Modules

## game101-protocol

Add:

```text
SignedClientEnvelope
SignedServerEnvelope
Signature
SignatureAlgorithm
device key messages
new error codes
```

## game101-transport

Add:

```text
security.rs
signed_envelope.rs
replay.rs
device_keys.rs
server_keys.rs
```

## game101-server-core

Add:

```text
SecurityService
SessionSecurityService
DeviceKeyService
ReplayProtectionService
ServerEnvelopeSigner
ClientEnvelopeVerifier
```

## game101-storage

Add:

```text
DeviceKeyRepository
migration for user_device_keys
```

## mobile Tauri Rust layer

Add:

```text
DeviceKeyStore
DeviceKeyManager
ClientEnvelopeSigner
ServerEnvelopeVerifier
```

Angular remains unaware of crypto internals.

---

# Part 9 — Validation Flow

## Client sending request

```text
1. Angular calls Tauri command.
2. Rust OnlineClient builds ClientEnvelope.
3. OnlineClient sets:
   - request_id
   - session_id
   - sequence
   - client_time_ms
   - key_id
4. OnlineClient encodes envelope.
5. OnlineClient signs envelope with device private key.
6. Transport sends SignedClientEnvelope.
```

## Server receiving request

```text
1. Decode SignedClientEnvelope.
2. Validate envelope and signature exist.
3. Load session.
4. Load device public key by key_id.
5. Check key belongs to session user.
6. Check key status.
7. Verify Ed25519 signature.
8. Check timestamp.
9. Check request_id replay.
10. Check sequence.
11. Dispatch business handler.
12. Build ServerEnvelope.
13. Sign ServerEnvelope.
14. Return/publish SignedServerEnvelope.
```

## Client receiving response/event

```text
1. Decode SignedServerEnvelope.
2. Find server public key by key_id.
3. Verify signature.
4. Check server sequence/revision.
5. Apply response/event.
```

---

# Part 10 — Tests

## Unit tests

Add tests:

### Secure transport config

- production plaintext rejected.
- development plaintext allowed only when explicit.
- TLS server-auth requires server name.
- mTLS client requires CA, client cert, client key.
- mTLS server requires client cert verification.
- private key paths/content are never leaked in error text.

### Envelope signing

- valid client envelope verifies.
- modified envelope fails verification.
- modified signature fails verification.
- wrong public key fails verification.
- unknown algorithm rejected.
- missing signature rejected.

### Replay protection

- first request_id accepted.
- repeated request_id rejected.
- increasing sequence accepted.
- repeated sequence rejected.
- lower sequence rejected.
- stale timestamp rejected.
- future timestamp beyond window rejected.

### Device keys

- active key accepted.
- unknown key rejected.
- revoked key rejected.
- rotated key rejected.
- rotating key within grace period accepted.
- rotating key after grace period rejected.

### Server signatures

- signed server response verifies on client.
- event with unknown server key rejected.
- event with invalid signature rejected.

## Integration smoke tests

Add ignored integration tests:

```rust
#[ignore]
async fn signed_request_over_tls_returns_signed_response()
```

Flow:
- start local backend with TLS dev certs;
- client connects;
- client sends signed heartbeat;
- server verifies;
- server returns signed heartbeat response;
- client verifies response.

Optional:

```rust
#[ignore]
async fn mtls_connection_accepts_valid_client_certificate()
```

---

# Part 11 — Done Criteria

This stage is complete when:

- secure transport config exists;
- plaintext transport is forbidden in production;
- Zenoh can run with TLS config;
- optional mTLS config is supported;
- protobuf envelopes are signed;
- unsigned messages are rejected;
- invalid signatures are rejected;
- replayed request_id is rejected;
- stale sequence is rejected;
- stale timestamp is rejected;
- device public keys are stored in PostgreSQL;
- revoked keys are rejected;
- key rotation API exists;
- server signs all responses/events;
- client verifies server responses/events;
- Angular does not know about signatures or keys;
- game/business logic does not know about TLS implementation.

---

# Practical MVP recommendation

Implement immediately:

```text
TLS 1.3
server certificate validation
protobuf signed envelopes
Ed25519
device keypair
request_id
sequence
timestamp
server response signatures
basic key revoke/rotate
```

Keep optional for later:

```text
mTLS for mobile clients
certificate pinning
production secure keychain implementation
automatic server key discovery
Redis-backed distributed replay cache
advanced key lifecycle automation
```

## Important final rule

Do not treat mTLS as user authentication.

Correct layering:

```text
TLS/mTLS:
  protects transport

Signed envelope:
  proves message key ownership

Session/auth:
  proves user identity

Authorization:
  decides whether action is allowed
```
