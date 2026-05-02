use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use game101_server_core::runtime::{
    ClaimResult, RoomSnapshotBlob, RuntimeSession, RuntimeStateStore, RuntimeStoreError, SessionId,
    keys,
};
use game101_server_core::storage::RoomId;

// ── Serializable session wrapper ──────────────────────────────────────────────

#[derive(Serialize, Deserialize)]
struct SessionDto {
    session_id: String,
    user_id: String,
    created_at: i64,
    expires_at: i64,
    active_room_id: Option<String>,
}

impl From<RuntimeSession> for SessionDto {
    fn from(s: RuntimeSession) -> Self {
        Self {
            session_id: s.session_id.0,
            user_id: s.user_id.0,
            created_at: s.created_at,
            expires_at: s.expires_at,
            active_room_id: s.active_room_id.map(|r| r.0),
        }
    }
}

impl From<SessionDto> for RuntimeSession {
    fn from(d: SessionDto) -> Self {
        use game101_server_core::storage::UserId;
        Self {
            session_id: SessionId(d.session_id),
            user_id: UserId(d.user_id),
            created_at: d.created_at,
            expires_at: d.expires_at,
            active_room_id: d.active_room_id.map(RoomId),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct SnapshotDto {
    room_id: String,
    revision: u64,
    /// snapshot bytes stored as hex string
    data_hex: String,
}

impl SnapshotDto {
    fn encode(room_id: String, revision: u64, data: Vec<u8>) -> Self {
        Self { room_id, revision, data_hex: hex::encode(&data) }
    }
    fn decode_data(&self) -> Result<Vec<u8>, RuntimeStoreError> {
        hex::decode(&self.data_hex)
            .map_err(|e| RuntimeStoreError::Serialization(e.to_string()))
    }
}

// ── Shared claim entry ────────────────────────────────────────────────────────

#[derive(Clone)]
struct ClaimEntry {
    node_id: String,
    expires_at: std::time::Instant,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

// ─────────────────────────────────────────────────────────────────────────────
// InMemoryRuntimeStateStore
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Default)]
pub struct InMemoryRuntimeStateStore {
    claims:    RwLock<HashMap<String, ClaimEntry>>,
    snapshots: RwLock<HashMap<String, SnapshotDto>>,
    sessions:  RwLock<HashMap<String, (SessionDto, std::time::Instant)>>,
}

impl InMemoryRuntimeStateStore {
    pub fn new() -> Self { Self::default() }
}

#[async_trait]
impl RuntimeStateStore for InMemoryRuntimeStateStore {
    async fn try_claim_room(
        &self,
        room_id: RoomId,
        node_id: &str,
        ttl: Duration,
    ) -> Result<ClaimResult, RuntimeStoreError> {
        let mut map = self.claims.write().await;
        let key = keys::room_owner(&room_id.0);
        let now = std::time::Instant::now();

        if let Some(entry) = map.get(&key) {
            if entry.expires_at > now {
                return Ok(ClaimResult::AlreadyClaimed { node_id: entry.node_id.clone() });
            }
        }

        map.insert(key, ClaimEntry { node_id: node_id.to_owned(), expires_at: now + ttl });
        Ok(ClaimResult::Claimed)
    }

    async fn renew_room_claim(
        &self,
        room_id: RoomId,
        node_id: &str,
        ttl: Duration,
    ) -> Result<(), RuntimeStoreError> {
        let mut map = self.claims.write().await;
        let key = keys::room_owner(&room_id.0);
        let now = std::time::Instant::now();

        match map.get_mut(&key) {
            Some(entry) if entry.expires_at > now && entry.node_id == node_id => {
                entry.expires_at = now + ttl;
                Ok(())
            }
            Some(entry) if entry.expires_at > now => Err(RuntimeStoreError::NotOwner),
            _ => {
                // Expired or missing — re-claim.
                map.insert(key, ClaimEntry { node_id: node_id.to_owned(), expires_at: now + ttl });
                Ok(())
            }
        }
    }

    async fn release_room_claim(
        &self,
        room_id: RoomId,
        node_id: &str,
    ) -> Result<(), RuntimeStoreError> {
        let mut map = self.claims.write().await;
        let key = keys::room_owner(&room_id.0);
        let now = std::time::Instant::now();

        match map.get(&key) {
            Some(entry) if entry.expires_at > now && entry.node_id != node_id => {
                Err(RuntimeStoreError::NotOwner)
            }
            _ => {
                map.remove(&key);
                Ok(())
            }
        }
    }

    async fn save_room_snapshot(
        &self,
        room_id: RoomId,
        revision: u64,
        snapshot: Vec<u8>,
    ) -> Result<(), RuntimeStoreError> {
        let key = keys::room_snapshot(&room_id.0);
        let dto = SnapshotDto::encode(room_id.0, revision, snapshot);
        self.snapshots.write().await.insert(key, dto);
        Ok(())
    }

    async fn load_room_snapshot(
        &self,
        room_id: RoomId,
    ) -> Result<Option<RoomSnapshotBlob>, RuntimeStoreError> {
        let key = keys::room_snapshot(&room_id.0);
        let map = self.snapshots.read().await;
        match map.get(&key) {
            None => Ok(None),
            Some(dto) => {
                let data = dto.decode_data()?;
                Ok(Some(RoomSnapshotBlob {
                    room_id: RoomId(dto.room_id.clone()),
                    revision: dto.revision,
                    data,
                }))
            }
        }
    }

    async fn save_session(
        &self,
        session: RuntimeSession,
        ttl: Duration,
    ) -> Result<(), RuntimeStoreError> {
        let key = keys::session(&session.session_id.0);
        let expires = std::time::Instant::now() + ttl;
        self.sessions.write().await.insert(key, (session.into(), expires));
        Ok(())
    }

    async fn load_session(
        &self,
        session_id: SessionId,
    ) -> Result<Option<RuntimeSession>, RuntimeStoreError> {
        let key = keys::session(&session_id.0);
        let map = self.sessions.read().await;
        Ok(map.get(&key).and_then(|(dto, expires)| {
            if *expires > std::time::Instant::now() {
                // Reconstruct from dto by cloning the raw fields
                use game101_server_core::storage::UserId;
                Some(RuntimeSession {
                    session_id: SessionId(dto.session_id.clone()),
                    user_id: UserId(dto.user_id.clone()),
                    created_at: dto.created_at,
                    expires_at: dto.expires_at,
                    active_room_id: dto.active_room_id.clone().map(RoomId),
                })
            } else {
                None
            }
        }))
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// RedisRuntimeStateStore
// ─────────────────────────────────────────────────────────────────────────────

pub struct RedisRuntimeStateStore {
    client: redis::Client,
}

impl RedisRuntimeStateStore {
    pub fn new(dsn: &str) -> Result<Self, redis::RedisError> {
        let client = redis::Client::open(dsn)?;
        Ok(Self { client })
    }

    async fn conn(&self) -> Result<redis::aio::MultiplexedConnection, RuntimeStoreError> {
        self.client
            .get_multiplexed_async_connection()
            .await
            .map_err(|e| RuntimeStoreError::Backend(e.to_string()))
    }
}

#[async_trait]
impl RuntimeStateStore for RedisRuntimeStateStore {
    async fn try_claim_room(
        &self,
        room_id: RoomId,
        node_id: &str,
        ttl: Duration,
    ) -> Result<ClaimResult, RuntimeStoreError> {
        use redis::AsyncCommands;
        let mut c = self.conn().await?;
        let key = keys::room_owner(&room_id.0);
        let ms = ttl.as_millis() as u64;

        let set: Option<String> = redis::cmd("SET")
            .arg(&key)
            .arg(node_id)
            .arg("NX")
            .arg("PX")
            .arg(ms)
            .query_async(&mut c)
            .await
            .map_err(|e| RuntimeStoreError::Backend(e.to_string()))?;

        if set.is_some() {
            Ok(ClaimResult::Claimed)
        } else {
            let owner: String = c
                .get(&key)
                .await
                .map_err(|e| RuntimeStoreError::Backend(e.to_string()))?;
            Ok(ClaimResult::AlreadyClaimed { node_id: owner })
        }
    }

    async fn renew_room_claim(
        &self,
        room_id: RoomId,
        node_id: &str,
        ttl: Duration,
    ) -> Result<(), RuntimeStoreError> {
        use redis::AsyncCommands;
        let mut c = self.conn().await?;
        let key = keys::room_owner(&room_id.0);
        let ms = ttl.as_millis() as i64;

        // Lua: compare-and-expire (only renew if owner matches)
        let script = redis::Script::new(
            r#"
            local v = redis.call('GET', KEYS[1])
            if v == ARGV[1] then
                return redis.call('PEXPIRE', KEYS[1], ARGV[2])
            elseif v == false then
                -- expired/missing: re-claim
                redis.call('SET', KEYS[1], ARGV[1], 'PX', ARGV[2])
                return 1
            else
                return 0
            end
            "#,
        );
        let result: i64 = script
            .key(&key)
            .arg(node_id)
            .arg(ms)
            .invoke_async(&mut c)
            .await
            .map_err(|e| RuntimeStoreError::Backend(e.to_string()))?;

        if result == 0 {
            Err(RuntimeStoreError::NotOwner)
        } else {
            Ok(())
        }
    }

    async fn release_room_claim(
        &self,
        room_id: RoomId,
        node_id: &str,
    ) -> Result<(), RuntimeStoreError> {
        let mut c = self.conn().await?;
        let key = keys::room_owner(&room_id.0);

        // Lua: delete only if owner matches
        let script = redis::Script::new(
            r#"
            local v = redis.call('GET', KEYS[1])
            if v == ARGV[1] or v == false then
                redis.call('DEL', KEYS[1])
                return 1
            else
                return 0
            end
            "#,
        );
        let result: i64 = script
            .key(&key)
            .arg(node_id)
            .invoke_async(&mut c)
            .await
            .map_err(|e| RuntimeStoreError::Backend(e.to_string()))?;

        if result == 0 {
            Err(RuntimeStoreError::NotOwner)
        } else {
            Ok(())
        }
    }

    async fn save_room_snapshot(
        &self,
        room_id: RoomId,
        revision: u64,
        snapshot: Vec<u8>,
    ) -> Result<(), RuntimeStoreError> {
        use redis::AsyncCommands;
        let mut c = self.conn().await?;
        let key = keys::room_snapshot(&room_id.0);
        let dto = SnapshotDto::encode(room_id.0, revision, snapshot);
        let json = serde_json::to_string(&dto)
            .map_err(|e| RuntimeStoreError::Serialization(e.to_string()))?;
        c.set::<_, _, ()>(&key, json)
            .await
            .map_err(|e| RuntimeStoreError::Backend(e.to_string()))
    }

    async fn load_room_snapshot(
        &self,
        room_id: RoomId,
    ) -> Result<Option<RoomSnapshotBlob>, RuntimeStoreError> {
        use redis::AsyncCommands;
        let mut c = self.conn().await?;
        let key = keys::room_snapshot(&room_id.0);
        let raw: Option<String> = c
            .get(&key)
            .await
            .map_err(|e| RuntimeStoreError::Backend(e.to_string()))?;

        match raw {
            None => Ok(None),
            Some(json) => {
                let dto: SnapshotDto = serde_json::from_str(&json)
                    .map_err(|e| RuntimeStoreError::Serialization(e.to_string()))?;
                let data = dto.decode_data()?;
                Ok(Some(RoomSnapshotBlob {
                    room_id: RoomId(dto.room_id),
                    revision: dto.revision,
                    data,
                }))
            }
        }
    }

    async fn save_session(
        &self,
        session: RuntimeSession,
        ttl: Duration,
    ) -> Result<(), RuntimeStoreError> {
        use redis::AsyncCommands;
        let mut c = self.conn().await?;
        let key = keys::session(&session.session_id.0);
        let secs = ttl.as_secs().max(1);
        let dto: SessionDto = session.into();
        let json = serde_json::to_string(&dto)
            .map_err(|e| RuntimeStoreError::Serialization(e.to_string()))?;
        c.set_ex::<_, _, ()>(&key, json, secs)
            .await
            .map_err(|e| RuntimeStoreError::Backend(e.to_string()))
    }

    async fn load_session(
        &self,
        session_id: SessionId,
    ) -> Result<Option<RuntimeSession>, RuntimeStoreError> {
        use redis::AsyncCommands;
        let mut c = self.conn().await?;
        let key = keys::session(&session_id.0);
        let raw: Option<String> = c
            .get(&key)
            .await
            .map_err(|e| RuntimeStoreError::Backend(e.to_string()))?;

        match raw {
            None => Ok(None),
            Some(json) => {
                let dto: SessionDto = serde_json::from_str(&json)
                    .map_err(|e| RuntimeStoreError::Serialization(e.to_string()))?;
                Ok(Some(dto.into()))
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Unit tests (in-memory — no Redis required)
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use game101_server_core::storage::UserId;

    fn store() -> InMemoryRuntimeStateStore { InMemoryRuntimeStateStore::new() }

    fn room(s: &str) -> RoomId { RoomId(s.to_owned()) }

    fn session(id: &str, user: &str) -> RuntimeSession {
        let now = now_ms();
        RuntimeSession {
            session_id: SessionId(id.to_owned()),
            user_id: UserId(user.to_owned()),
            created_at: now,
            expires_at: now + 3_600_000,
            active_room_id: None,
        }
    }

    // ── Claims ────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn memory_claim_succeeds() {
        let s = store();
        let r = s.try_claim_room(room("r1"), "node-a", Duration::from_secs(60)).await.unwrap();
        assert_eq!(r, ClaimResult::Claimed);
    }

    #[tokio::test]
    async fn second_memory_claim_fails() {
        let s = store();
        s.try_claim_room(room("r2"), "node-a", Duration::from_secs(60)).await.unwrap();
        let r = s.try_claim_room(room("r2"), "node-b", Duration::from_secs(60)).await.unwrap();
        assert_eq!(r, ClaimResult::AlreadyClaimed { node_id: "node-a".into() });
    }

    #[tokio::test]
    async fn renew_works_for_owner() {
        let s = store();
        s.try_claim_room(room("r3"), "node-a", Duration::from_secs(60)).await.unwrap();
        s.renew_room_claim(room("r3"), "node-a", Duration::from_secs(120)).await.unwrap();
    }

    #[tokio::test]
    async fn renew_fails_for_non_owner() {
        let s = store();
        s.try_claim_room(room("r4"), "node-a", Duration::from_secs(60)).await.unwrap();
        let err = s.renew_room_claim(room("r4"), "node-b", Duration::from_secs(60)).await;
        assert!(matches!(err, Err(RuntimeStoreError::NotOwner)));
    }

    #[tokio::test]
    async fn release_works_only_for_owner() {
        let s = store();
        s.try_claim_room(room("r5"), "node-a", Duration::from_secs(60)).await.unwrap();

        let err = s.release_room_claim(room("r5"), "node-b").await;
        assert!(matches!(err, Err(RuntimeStoreError::NotOwner)));

        s.release_room_claim(room("r5"), "node-a").await.unwrap();
        // After release, another node can claim it
        let r = s.try_claim_room(room("r5"), "node-b", Duration::from_secs(60)).await.unwrap();
        assert_eq!(r, ClaimResult::Claimed);
    }

    // ── Snapshot ──────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn snapshot_save_and_load() {
        let s = store();
        s.save_room_snapshot(room("r6"), 42, vec![1, 2, 3]).await.unwrap();
        let blob = s.load_room_snapshot(room("r6")).await.unwrap().unwrap();
        assert_eq!(blob.revision, 42);
        assert_eq!(blob.data, vec![1, 2, 3]);
    }

    #[tokio::test]
    async fn snapshot_missing_returns_none() {
        let s = store();
        let r = s.load_room_snapshot(room("r-missing")).await.unwrap();
        assert!(r.is_none());
    }

    // ── Sessions ──────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn session_save_and_load() {
        let s = store();
        let sess = session("sess-1", "user-1");
        s.save_session(sess.clone(), Duration::from_secs(60)).await.unwrap();
        let loaded = s.load_session(SessionId("sess-1".into())).await.unwrap().unwrap();
        assert_eq!(loaded.user_id.0, "user-1");
    }

    #[tokio::test]
    async fn session_expired_returns_none() {
        let s = store();
        let sess = session("sess-2", "user-2");
        // TTL of 1ms — will expire before we read
        s.save_session(sess, Duration::from_millis(1)).await.unwrap();
        tokio::time::sleep(Duration::from_millis(5)).await;
        let r = s.load_session(SessionId("sess-2".into())).await.unwrap();
        assert!(r.is_none());
    }

    // ── Redis tests (requires redis-integration feature + local Redis) ─────────

    #[cfg(feature = "redis-integration")]
    mod redis_tests {
        use super::*;

        fn redis_store() -> RedisRuntimeStateStore {
            RedisRuntimeStateStore::new("redis://127.0.0.1:6379").unwrap()
        }

        #[tokio::test]
        async fn redis_claim_lifecycle() {
            let s = redis_store();
            let room_id = RoomId(format!("test-{}", uuid::Uuid::new_v4()));
            let r = s.try_claim_room(room_id.clone(), "node-x", Duration::from_secs(10)).await.unwrap();
            assert_eq!(r, ClaimResult::Claimed);

            let r2 = s.try_claim_room(room_id.clone(), "node-y", Duration::from_secs(10)).await.unwrap();
            assert!(matches!(r2, ClaimResult::AlreadyClaimed { .. }));

            s.renew_room_claim(room_id.clone(), "node-x", Duration::from_secs(20)).await.unwrap();
            s.release_room_claim(room_id, "node-x").await.unwrap();
        }

        #[tokio::test]
        async fn redis_session_round_trip() {
            let s = redis_store();
            let sess = session(&format!("rsess-{}", uuid::Uuid::new_v4()), "ruser-1");
            let id = sess.session_id.clone();
            s.save_session(sess, Duration::from_secs(30)).await.unwrap();
            let loaded = s.load_session(id).await.unwrap().unwrap();
            assert_eq!(loaded.user_id.0, "ruser-1");
        }
    }
}
