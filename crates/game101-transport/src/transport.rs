use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use futures::stream::BoxStream;
use thiserror::Error;
use tokio::sync::RwLock;

use game101_protocol::{ClientEnvelope, ServerEnvelope};

// ── Errors ────────────────────────────────────────────────────────────────────

#[derive(Debug, Error)]
pub enum TransportError {
    #[error("not connected")]
    NotConnected,
    #[error("request timed out")]
    Timeout,
    #[error("encode error: {0}")]
    Encode(#[from] prost::EncodeError),
    #[error("decode error: {0}")]
    Decode(#[from] prost::DecodeError),
    #[error("zenoh error: {0}")]
    Zenoh(String),
    #[error("no reply received")]
    NoReply,
}

// ── Transport kind ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransportKind {
    InternetZenoh,
    Bluetooth,
    LocalLan,
}

// ── Status ─────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportStatus {
    Disconnected,
    Connecting,
    Connected,
    Reconnecting { attempt: u32 },
    Failed,
}

// ── Events ─────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub enum DisconnectReason {
    Requested,
    NetworkError(String),
    SessionExpired,
    ServerShutdown,
}

#[derive(Debug, Clone)]
pub enum TransportEvent {
    Connecting {
        kind: TransportKind,
    },
    Connected {
        kind: TransportKind,
    },
    Disconnected {
        kind: TransportKind,
        reason: DisconnectReason,
    },
    Reconnecting {
        kind: TransportKind,
        attempt: u32,
    },
    Reconnected {
        kind: TransportKind,
    },
    ConnectionFailed {
        kind: TransportKind,
        error: String,
    },
    MessageDecodeFailed {
        error: String,
    },
}

// ── Reconnect policy ───────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct ReconnectPolicy {
    pub enabled: bool,
    pub initial_delay_ms: u64,
    pub max_delay_ms: u64,
    pub multiplier: f32,
    pub jitter_ms: u64,
    pub max_attempts: Option<u32>,
}

impl Default for ReconnectPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            initial_delay_ms: 250,
            max_delay_ms: 5000,
            multiplier: 1.7,
            jitter_ms: 150,
            max_attempts: None,
        }
    }
}

// ── Connect options ────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct ConnectOptions {
    pub locators: Vec<String>,
    /// Identifies this client instance on the wire (e.g. per-connection UUID).
    pub client_id: String,
    pub reconnect_policy: ReconnectPolicy,
}

// ── Topic ──────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub enum TransportTopic {
    UserInbox {
        user_id: String,
    },
    RoomEvents {
        room_id: String,
    },
    ClientReply {
        client_id: String,
        request_id: String,
    },
    Health,
}

impl TransportTopic {
    pub fn key_expr(&self) -> String {
        match self {
            TransportTopic::UserInbox { user_id } => {
                format!("game101/v1/user/{user_id}/inbox")
            }
            TransportTopic::RoomEvents { room_id } => {
                format!("game101/v1/room/{room_id}/events")
            }
            TransportTopic::ClientReply {
                client_id,
                request_id,
            } => {
                format!("game101/v1/client/{client_id}/reply/{request_id}")
            }
            TransportTopic::Health => {
                crate::keys::HEALTH_QUERYABLE.to_string()
            }
        }
    }
}

// ── Transport trait ────────────────────────────────────────────────────────────

#[async_trait]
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

// ── Selector ───────────────────────────────────────────────────────────────────

pub struct TransportSelector {
    adapters: HashMap<TransportKind, Arc<dyn GameTransport>>,
    active: RwLock<Option<TransportKind>>,
}

impl TransportSelector {
    pub fn new(adapters: HashMap<TransportKind, Arc<dyn GameTransport>>) -> Self {
        Self {
            adapters,
            active: RwLock::new(None),
        }
    }

    pub async fn connect_with(
        &self,
        kind: TransportKind,
        options: ConnectOptions,
    ) -> Result<(), TransportError> {
        let adapter = self
            .adapters
            .get(&kind)
            .ok_or(TransportError::NotConnected)?;

        adapter.connect(options).await?;
        *self.active.write().await = Some(kind);
        Ok(())
    }

    pub async fn active_kind(&self) -> Option<TransportKind> {
        *self.active.read().await
    }

    pub fn active_transport(&self) -> Option<Arc<dyn GameTransport>> {
        let kind = self.active.try_read().ok()?.as_ref().copied()?;
        self.adapters.get(&kind).cloned()
    }
}
