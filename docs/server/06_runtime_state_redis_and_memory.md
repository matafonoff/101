# Stage 06 — Runtime State: Redis and In-Memory

## Goal

Implement runtime state abstraction that supports distributed Redis mode and standalone memory mode.

## Crates

Work in:

```text
/crates/game101-server-core
/crates/game101-redis
```

## RuntimeStateStore trait

Define in `game101-server-core`:

```rust
#[async_trait::async_trait]
pub trait RuntimeStateStore: Send + Sync {
    async fn try_claim_room(
        &self,
        room_id: RoomId,
        node_id: &str,
        ttl: Duration,
    ) -> Result<ClaimResult, RuntimeStoreError>;

    async fn renew_room_claim(
        &self,
        room_id: RoomId,
        node_id: &str,
        ttl: Duration,
    ) -> Result<(), RuntimeStoreError>;

    async fn release_room_claim(
        &self,
        room_id: RoomId,
        node_id: &str,
    ) -> Result<(), RuntimeStoreError>;

    async fn save_room_snapshot(
        &self,
        room_id: RoomId,
        revision: u64,
        snapshot: Vec<u8>,
    ) -> Result<(), RuntimeStoreError>;

    async fn load_room_snapshot(
        &self,
        room_id: RoomId,
    ) -> Result<Option<RoomSnapshotBlob>, RuntimeStoreError>;

    async fn save_session(
        &self,
        session: RuntimeSession,
        ttl: Duration,
    ) -> Result<(), RuntimeStoreError>;

    async fn load_session(
        &self,
        session_id: SessionId,
    ) -> Result<Option<RuntimeSession>, RuntimeStoreError>;
}
```

## Claim result

```rust
pub enum ClaimResult {
    Claimed,
    AlreadyClaimed { node_id: String },
}
```

## Redis keys

Use:

```text
game101:room:{room_id}:owner
game101:room:{room_id}:snapshot
game101:session:{session_id}
game101:user:{user_id}:presence
game101:ratelimit:{scope}:{id}
```

## Redis room claim

Implement claim with SET NX PX semantics.

Renew safely:

- renew only if current owner value equals this node id;
- use Lua script or compare-and-set pattern.

Release safely:

- delete only if owner equals this node id.

## Snapshot format

Use protobuf bytes or bincode for internal snapshot.

Prefer protobuf if snapshot needs cross-version tolerance.

For MVP:

- serialize a dedicated internal snapshot DTO;
- include room revision;
- include full server game state;
- never publish this blob to clients.

## In-memory implementation

Create:

```rust
pub struct InMemoryRuntimeStateStore
```

Use `tokio::sync::RwLock<HashMap<...>>` or `DashMap`.

Standalone limitations:

- no cross-instance failover;
- no distributed locks;
- state lost on process death;
- PostgreSQL durable entities remain.

## Tests

- memory claim succeeds;
- second memory claim fails;
- renew works for owner;
- renew fails for non-owner;
- release works only for owner;
- snapshot save/load;
- session save/load;
- Redis implementation tests behind `redis-integration` feature.

## Done criteria

- runtime state abstraction exists;
- memory store works;
- Redis store compiles;
- server can select Redis or memory mode.
