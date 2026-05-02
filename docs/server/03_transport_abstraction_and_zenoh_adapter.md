# Stage 03 — Transport Abstraction and Zenoh Adapter

## Goal

Implement transport abstraction and first concrete adapter: `ZenohTransportAdapter`.

No WebSocket adapter.

## Crate

Work in:

```text
/crates/game101-transport
```

## Dependencies

Use:

```toml
async-trait = "0.1"
futures = "0.3"
tokio = { version = "1", features = ["sync", "time", "macros", "rt-multi-thread"] }
thiserror = "1"
tracing = "0.1"
zenoh = "1"
prost = "0.13"
game101-protocol = { path = "../game101-protocol" }
```

Use compatible versions from the workspace if already defined.

## Transport trait

Create:

```rust
#[async_trait::async_trait]
pub trait GameTransport: Send + Sync {
    async fn connect(&self, options: ConnectOptions) -> Result<(), TransportError>;
    async fn disconnect(&self) -> Result<(), TransportError>;

    async fn request(
        &self,
        envelope: ClientEnvelope,
        timeout: Duration,
    ) -> Result<ServerEnvelope, TransportError>;

    async fn publish(&self, envelope: ClientEnvelope) -> Result<(), TransportError>;

    async fn subscribe(
        &self,
        topic: TransportTopic,
    ) -> Result<BoxStream<'static, Result<ServerEnvelope, TransportError>>, TransportError>;

    fn status(&self) -> TransportStatus;
    fn events(&self) -> BoxStream<'static, TransportEvent>;
}
```

## Transport kind

```rust
pub enum TransportKind {
    InternetZenoh,
    Bluetooth,
    LocalLan,
}
```

No WebSocket variant.

## Transport status

```rust
pub enum TransportStatus {
    Disconnected,
    Connecting,
    Connected,
    Reconnecting { attempt: u32 },
    Failed,
}
```

## Transport events

```rust
pub enum TransportEvent {
    Connecting { kind: TransportKind },
    Connected { kind: TransportKind },
    Disconnected { kind: TransportKind, reason: DisconnectReason },
    Reconnecting { kind: TransportKind, attempt: u32 },
    Reconnected { kind: TransportKind },
    ConnectionFailed { kind: TransportKind, error: String },
    MessageDecodeFailed { error: String },
}
```

## Reconnect policy

```rust
pub struct ReconnectPolicy {
    pub enabled: bool,
    pub initial_delay_ms: u64,
    pub max_delay_ms: u64,
    pub multiplier: f32,
    pub jitter_ms: u64,
    pub max_attempts: Option<u32>,
}
```

Default:

```text
enabled = true
initial_delay_ms = 250
max_delay_ms = 5000
multiplier = 1.7
jitter_ms = 150
max_attempts = None
```

## Zenoh topic conventions

Use key expressions:

```text
game101/v1/rpc/{server_node_id}
game101/v1/user/{user_id}/inbox
game101/v1/room/{room_id}/events
game101/v1/client/{client_id}/reply/{request_id}
game101/v1/health/{server_node_id}
```

Request/reply can use zenoh query/reply.

Pub/sub uses room/user key expressions.

## Zenoh adapter implementation

Create:

```rust
pub struct ZenohTransportAdapter {
    config: ZenohClientConfig,
    session: RwLock<Option<zenoh::Session>>,
    status: watch::Sender<TransportStatus>,
    events: broadcast::Sender<TransportEvent>,
}
```

Implement:

- connect;
- disconnect;
- request via query/reply or request key + reply topic;
- publish;
- subscribe;
- decode/encode protobuf with `prost::Message`.

## Encoding helpers

```rust
pub fn encode_client_envelope(envelope: &ClientEnvelope) -> Result<Vec<u8>, TransportError>;
pub fn decode_server_envelope(bytes: &[u8]) -> Result<ServerEnvelope, TransportError>;
```

## TransportSelector

```rust
pub struct TransportSelector {
    adapters: HashMap<TransportKind, Arc<dyn GameTransport>>,
    active: RwLock<Option<TransportKind>>,
}
```

Methods:

```rust
pub async fn connect_with(&self, kind: TransportKind, options: ConnectOptions) -> Result<(), TransportError>;
pub fn active_kind(&self) -> Option<TransportKind>;
pub fn active_transport(&self) -> Option<Arc<dyn GameTransport>>;
```

## Tests

Use mock transport for trait-level tests:

- selector chooses active adapter;
- reconnect policy default;
- encode/decode helpers;
- request timeout with mock;
- subscribe stream with mock.

Zenoh integration tests may be ignored by default if they require a router.

## Done criteria

- No WebSocket code exists.
- Transport abstraction compiles.
- Zenoh adapter compiles.
- Zenoh details do not leak above adapter layer.
- Mock transport tests pass.
