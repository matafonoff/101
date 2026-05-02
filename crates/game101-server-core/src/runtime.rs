use std::time::Duration;

use async_trait::async_trait;
use thiserror::Error;

use crate::storage::{RoomId, UserId};

// ── Identifiers ───────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SessionId(pub String);

impl From<&str> for SessionId {
    fn from(s: &str) -> Self { Self(s.to_owned()) }
}

impl std::fmt::Display for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

// ── Domain types ──────────────────────────────────────────────────────────────

/// A session record stored in the runtime store (Redis or in-memory).
#[derive(Clone, Debug)]
pub struct RuntimeSession {
    pub session_id: SessionId,
    pub user_id: UserId,
    /// Unix milliseconds
    pub created_at: i64,
    /// Unix milliseconds
    pub expires_at: i64,
    pub active_room_id: Option<RoomId>,
}

/// A compressed room state blob for snapshot/restore.
#[derive(Clone, Debug)]
pub struct RoomSnapshotBlob {
    pub room_id: RoomId,
    pub revision: u64,
    pub data: Vec<u8>,
}

/// Result of a room-claim attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClaimResult {
    Claimed,
    AlreadyClaimed { node_id: String },
}

// ── Errors ────────────────────────────────────────────────────────────────────

#[derive(Debug, Error)]
pub enum RuntimeStoreError {
    #[error("backend error: {0}")]
    Backend(String),
    #[error("serialization error: {0}")]
    Serialization(String),
    #[error("not owner")]
    NotOwner,
}

// ── Redis key helpers ─────────────────────────────────────────────────────────

pub mod keys {
    pub fn room_owner(room_id: &str)    -> String { format!("game101:room:{room_id}:owner") }
    pub fn room_snapshot(room_id: &str) -> String { format!("game101:room:{room_id}:snapshot") }
    pub fn session(session_id: &str)    -> String { format!("game101:session:{session_id}") }
    pub fn user_presence(user_id: &str) -> String { format!("game101:user:{user_id}:presence") }
    pub fn ratelimit(scope: &str, id: &str) -> String { format!("game101:ratelimit:{scope}:{id}") }
}

// ── Trait ─────────────────────────────────────────────────────────────────────

#[async_trait]
pub trait RuntimeStateStore: Send + Sync {
    /// Attempt to claim ownership of a room for this node.
    /// Uses SET NX PX semantics (create only if absent).
    async fn try_claim_room(
        &self,
        room_id: RoomId,
        node_id: &str,
        ttl: Duration,
    ) -> Result<ClaimResult, RuntimeStoreError>;

    /// Renew the TTL of a room claim — only if we are still the owner.
    async fn renew_room_claim(
        &self,
        room_id: RoomId,
        node_id: &str,
        ttl: Duration,
    ) -> Result<(), RuntimeStoreError>;

    /// Release a room claim — only if we are still the owner.
    async fn release_room_claim(
        &self,
        room_id: RoomId,
        node_id: &str,
    ) -> Result<(), RuntimeStoreError>;

    /// Persist a room snapshot (revision-tagged opaque bytes).
    async fn save_room_snapshot(
        &self,
        room_id: RoomId,
        revision: u64,
        snapshot: Vec<u8>,
    ) -> Result<(), RuntimeStoreError>;

    /// Load the latest room snapshot, if any.
    async fn load_room_snapshot(
        &self,
        room_id: RoomId,
    ) -> Result<Option<RoomSnapshotBlob>, RuntimeStoreError>;

    /// Persist a session (with TTL).
    async fn save_session(
        &self,
        session: RuntimeSession,
        ttl: Duration,
    ) -> Result<(), RuntimeStoreError>;

    /// Load a session by ID, returning `None` if expired or absent.
    async fn load_session(
        &self,
        session_id: SessionId,
    ) -> Result<Option<RuntimeSession>, RuntimeStoreError>;
}
