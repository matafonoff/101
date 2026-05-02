use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use futures::stream::{self, BoxStream, StreamExt};
use prost::Message;
use tokio::sync::{broadcast, watch, Mutex, Notify, RwLock};
use tracing::{debug, info, warn};

use game101_protocol::{
    ClientEnvelope, ServerEnvelope, SignedClientEnvelope, SignedServerEnvelope,
};

use crate::keys::RPC_QUERYABLE;
use crate::security::{RuntimeEnvironment, SecureTransportConfig, SecureTransportMode};
use crate::transport::{
    ConnectOptions, DisconnectReason, GameTransport, TransportError, TransportEvent, TransportKind,
    TransportStatus, TransportTopic,
};

// ── Config ─────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct ZenohClientConfig {
    pub locators: Vec<String>,
    pub client_id: String,
    /// Security config applied when opening the zenoh session.
    /// See config/zenoh/ templates for corresponding json5 examples.
    pub security: SecureTransportConfig,
}

// ── Low-level encoding helpers (unsigned) ─────────────────────────────────────

pub fn encode_client_envelope(envelope: &ClientEnvelope) -> Result<Vec<u8>, TransportError> {
    Ok(envelope.encode_to_vec())
}

pub fn decode_server_envelope(bytes: &[u8]) -> Result<ServerEnvelope, TransportError> {
    ServerEnvelope::decode(bytes).map_err(TransportError::Decode)
}

// ── Wire-level helpers (signed) ───────────────────────────────────────────────

pub fn encode_signed_client(signed: &SignedClientEnvelope) -> Result<Vec<u8>, TransportError> {
    Ok(signed.encode_to_vec())
}

pub fn decode_signed_server(bytes: &[u8]) -> Result<SignedServerEnvelope, TransportError> {
    SignedServerEnvelope::decode(bytes).map_err(TransportError::Decode)
}

// ── Zenoh config builder ───────────────────────────────────────────────────────

fn build_zenoh_config(
    locators: &[String],
    security: &SecureTransportConfig,
) -> Result<zenoh::Config, TransportError> {
    if security.environment == RuntimeEnvironment::Production
        && security.mode == SecureTransportMode::PlaintextDevOnly
    {
        return Err(TransportError::Zenoh(
            "plaintext transport is forbidden in production".into(),
        ));
    }

    let mut zconfig = zenoh::Config::default();

    if !locators.is_empty() {
        let items: Vec<String> = locators.iter().map(|l| format!("\"{l}\"")).collect();
        let json = format!("[{}]", items.join(","));
        zconfig
            .insert_json5("connect/endpoints", &json)
            .map_err(|e| TransportError::Zenoh(e.to_string()))?;
    }

    match &security.mode {
        SecureTransportMode::PlaintextDevOnly => {
            // No TLS configuration needed.
            // See config/zenoh/dev.plaintext.template.json5 for reference.
        }
        SecureTransportMode::TlsServerAuth => {
            // Configure TLS server authentication.
            // See config/zenoh/client.tls.template.json5 for reference.
            if let Some(ca_path) = &security.ca_certificate_path {
                let ca_str = ca_path.to_string_lossy();
                zconfig
                    .insert_json5(
                        "transport/unicast/lowlatency",
                        "false",
                    )
                    .ok();
                zconfig
                    .insert_json5(
                        "transport/link/tls/root_ca_certificate",
                        &format!("\"{ca_str}\""),
                    )
                    .map_err(|e| TransportError::Zenoh(e.to_string()))?;
            }
        }
        SecureTransportMode::MutualTls => {
            // Configure mutual TLS.
            // See config/zenoh/client.mtls.template.json5 for reference.
            if let Some(ca_path) = &security.ca_certificate_path {
                let ca_str = ca_path.to_string_lossy();
                zconfig
                    .insert_json5(
                        "transport/link/tls/root_ca_certificate",
                        &format!("\"{ca_str}\""),
                    )
                    .map_err(|e| TransportError::Zenoh(e.to_string()))?;
            }
            if let Some(cert_path) = &security.client_certificate_path {
                let cert_str = cert_path.to_string_lossy();
                zconfig
                    .insert_json5(
                        "transport/link/tls/client_certificate",
                        &format!("\"{cert_str}\""),
                    )
                    .map_err(|e| TransportError::Zenoh(e.to_string()))?;
            }
            // Note: client private key path goes to OS keychain in production.
            // For dev/test only, load from file. See TODO in DeviceKeyStore.
        }
    }

    Ok(zconfig)
}

// ── Adapter inner state (Arc-shared so reconnect tasks can own a ref) ──────────

struct ZenohTransportAdapterInner {
    config: ZenohClientConfig,
    session: RwLock<Option<zenoh::Session>>,
    status: watch::Sender<TransportStatus>,
    events: broadcast::Sender<TransportEvent>,
    /// Stores the most-recent ConnectOptions so the reconnect task can reuse them.
    connect_options: Mutex<Option<ConnectOptions>>,
    reconnecting: AtomicBool,
    /// true when the OS has at least one non-loopback interface with an address.
    network_gate: Arc<AtomicBool>,
    /// Notified when network_gate transitions false → true.
    network_notify: Arc<Notify>,
}

impl ZenohTransportAdapterInner {
    fn new(
        config: ZenohClientConfig,
        network_gate: Arc<AtomicBool>,
        network_notify: Arc<Notify>,
    ) -> Arc<Self> {
        let (status_tx, _) = watch::channel(TransportStatus::Disconnected);
        let (events_tx, _) = broadcast::channel(64);
        Arc::new(Self {
            config,
            session: RwLock::new(None),
            status: status_tx,
            events: events_tx,
            connect_options: Mutex::new(None),
            reconnecting: AtomicBool::new(false),
            network_gate,
            network_notify,
        })
    }

    fn set_status(&self, s: TransportStatus) {
        let _ = self.status.send(s);
    }

    fn emit_event(&self, e: TransportEvent) {
        let _ = self.events.send(e);
    }

    /// If a request fails with a fatal transport error, start a background
    /// reconnect task (if one isn't already running).
    fn maybe_reconnect(self: &Arc<Self>, error: &TransportError) {
        let fatal = matches!(
            error,
            TransportError::Zenoh(_) | TransportError::NotConnected | TransportError::NoReply
        );
        if !fatal {
            return;
        }
        if self.reconnecting.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            return;
        }
        let inner = Arc::clone(self);
        tokio::spawn(async move { inner.run_reconnect_loop().await });
    }

    async fn run_reconnect_loop(self: Arc<Self>) {
        let _ = self.session.write().await.take();
        self.set_status(TransportStatus::Disconnected);
        self.emit_event(TransportEvent::Disconnected {
            kind: TransportKind::InternetZenoh,
            reason: DisconnectReason::NetworkError("session error".into()),
        });

        let opts = match self.connect_options.lock().await.clone() {
            Some(o) => o,
            None => {
                warn!("reconnect: no connect options stored; giving up");
                self.set_status(TransportStatus::Failed);
                self.emit_event(TransportEvent::ConnectionFailed {
                    kind: TransportKind::InternetZenoh,
                    error: "no connect options".into(),
                });
                self.reconnecting.store(false, Ordering::SeqCst);
                return;
            }
        };

        let policy = opts.reconnect_policy.clone();
        if !policy.enabled {
            self.set_status(TransportStatus::Failed);
            self.reconnecting.store(false, Ordering::SeqCst);
            return;
        }

        let mut delay_ms = policy.initial_delay_ms;
        let max_attempts = policy.max_attempts.unwrap_or(u32::MAX);

        for attempt in 1..=max_attempts {
            let jitter = if policy.jitter_ms > 0 {
                rand::random::<u64>() % policy.jitter_ms
            } else {
                0
            };
            tokio::time::sleep(Duration::from_millis(delay_ms + jitter)).await;

            self.set_status(TransportStatus::Reconnecting { attempt });
            self.emit_event(TransportEvent::Reconnecting {
                kind: TransportKind::InternetZenoh,
                attempt,
            });

            info!(%attempt, "reconnect attempt");
            let zconfig = match build_zenoh_config(&opts.locators, &self.config.security) {
                Ok(c) => c,
                Err(e) => {
                    warn!(%e, "reconnect: config error");
                    self.set_status(TransportStatus::Failed);
                    self.emit_event(TransportEvent::ConnectionFailed {
                        kind: TransportKind::InternetZenoh,
                        error: e.to_string(),
                    });
                    break;
                }
            };

            // Wait until the OS reports a usable network interface.
            while !self.network_gate.load(Ordering::Acquire) {
                debug!("reconnect: no network interface, waiting");
                self.network_notify.notified().await;
            }

            match zenoh::open(zconfig).await {
                Ok(session) => {
                    info!(%attempt, "reconnect: session restored");
                    *self.session.write().await = Some(session);
                    self.set_status(TransportStatus::Connected);
                    self.emit_event(TransportEvent::Reconnected {
                        kind: TransportKind::InternetZenoh,
                    });
                    self.reconnecting.store(false, Ordering::SeqCst);
                    return;
                }
                Err(e) => {
                    warn!(%attempt, error = %e, "reconnect attempt failed");
                    delay_ms = ((delay_ms as f64 * policy.multiplier as f64) as u64)
                        .min(policy.max_delay_ms);
                }
            }
        }

        self.set_status(TransportStatus::Failed);
        self.emit_event(TransportEvent::ConnectionFailed {
            kind: TransportKind::InternetZenoh,
            error: "max reconnect attempts reached".into(),
        });
        self.reconnecting.store(false, Ordering::SeqCst);
    }
}

// ── Public adapter (thin wrapper around Arc<Inner>) ───────────────────────────

pub struct ZenohTransportAdapter {
    inner: Arc<ZenohTransportAdapterInner>,
}

impl ZenohTransportAdapter {
    pub fn new(
        config: ZenohClientConfig,
        network_gate: Arc<AtomicBool>,
        network_notify: Arc<Notify>,
    ) -> Self {
        Self {
            inner: ZenohTransportAdapterInner::new(config, network_gate, network_notify),
        }
    }

    /// Enter the reconnect loop without doing a full disconnect.
    ///
    /// Unlike `disconnect()`, this preserves `connect_options` so the loop can
    /// reuse them. Intended for use when an initial ping fails — the Zenoh
    /// session opened but the game server did not respond.
    pub fn enter_reconnect_if_idle(&self) {
        let inner = Arc::clone(&self.inner);
        // Spawn a task that drops the session and triggers the reconnect loop.
        // The loop itself is idempotent via the `reconnecting` AtomicBool.
        tokio::spawn(async move {
            // Drop the session without clearing connect_options.
            let _ = inner.session.write().await.take();
            inner.run_reconnect_loop().await;
        });
    }
}

#[async_trait]
impl GameTransport for ZenohTransportAdapter {
    async fn connect(&self, options: ConnectOptions) -> Result<(), TransportError> {
        let inner = &self.inner;
        inner.set_status(TransportStatus::Connecting);
        inner.emit_event(TransportEvent::Connecting {
            kind: TransportKind::InternetZenoh,
        });

        *inner.connect_options.lock().await = Some(options.clone());
        let zconfig = build_zenoh_config(&options.locators, &inner.config.security)?;

        let session = zenoh::open(zconfig)
            .await
            .map_err(|e| TransportError::Zenoh(e.to_string()))?;

        info!(client_id = %inner.config.client_id, "zenoh session opened");
        *inner.session.write().await = Some(session);
        inner.set_status(TransportStatus::Connected);
        inner.emit_event(TransportEvent::Connected {
            kind: TransportKind::InternetZenoh,
        });
        Ok(())
    }

    async fn disconnect(&self) -> Result<(), TransportError> {
        let inner = &self.inner;
        // Stop any in-progress reconnect from looping by clearing options.
        *inner.connect_options.lock().await = None;
        let session = inner.session.write().await.take();
        if let Some(s) = session {
            s.close().await.map_err(|e| TransportError::Zenoh(e.to_string()))?;
        }
        inner.set_status(TransportStatus::Disconnected);
        inner.emit_event(TransportEvent::Disconnected {
            kind: TransportKind::InternetZenoh,
            reason: DisconnectReason::Requested,
        });
        Ok(())
    }

    async fn request(
        &self,
        envelope: ClientEnvelope,
        timeout: Duration,
    ) -> Result<ServerEnvelope, TransportError> {
        let inner = &self.inner;
        let guard = inner.session.read().await;
        let session = match guard.as_ref() {
            Some(s) => s,
            None => {
                let err = TransportError::NotConnected;
                inner.maybe_reconnect(&err);
                return Err(err);
            }
        };

        let payload = encode_client_envelope(&envelope)?;
        let key = RPC_QUERYABLE;

        debug!(%key, "sending zenoh request");

        let replies = match session
            .get(&key as &str)
            .payload(payload)
            .timeout(timeout)
            .await
        {
            Ok(r) => r,
            Err(e) => {
                let err = TransportError::Zenoh(e.to_string());
                inner.maybe_reconnect(&err);
                return Err(err);
            }
        };

        let reply = tokio::time::timeout(timeout, async {
            replies.recv_async().await.ok()
        })
        .await
        .map_err(|_| TransportError::Timeout)?
        .ok_or_else(|| {
            let err = TransportError::NoReply;
            inner.maybe_reconnect(&err);
            err
        })?;

        let sample = reply
            .into_result()
            .map_err(|e| {
                let err = TransportError::Zenoh(e.to_string());
                inner.maybe_reconnect(&err);
                err
            })?;

        let bytes: Vec<u8> = sample.payload().to_bytes().into_owned();
        decode_server_envelope(&bytes)
    }

    async fn publish(&self, envelope: ClientEnvelope) -> Result<(), TransportError> {
        let inner = &self.inner;
        let guard = inner.session.read().await;
        let session = guard.as_ref().ok_or(TransportError::NotConnected)?;

        let payload = encode_client_envelope(&envelope)?;
        let key = RPC_QUERYABLE;

        session
            .put(&key as &str, payload)
            .await
            .map_err(|e| TransportError::Zenoh(e.to_string()))?;

        Ok(())
    }

    async fn subscribe(
        &self,
        topic: TransportTopic,
    ) -> Result<BoxStream<'static, Result<ServerEnvelope, TransportError>>, TransportError> {
        let inner = &self.inner;
        let guard = inner.session.read().await;
        let session = guard.as_ref().ok_or(TransportError::NotConnected)?;

        let key = topic.key_expr();
        debug!(%key, "subscribing to zenoh topic");

        let subscriber = session
            .declare_subscriber(&key as &str)
            .await
            .map_err(|e| TransportError::Zenoh(e.to_string()))?;

        let stream = stream::unfold(subscriber, |sub| async move {
            match sub.recv_async().await {
                Ok(sample) => {
                    let bytes: Vec<u8> = sample.payload().to_bytes().into_owned();
                    let result = decode_server_envelope(&bytes);
                    Some((result, sub))
                }
                Err(_) => None,
            }
        })
        .boxed();

        Ok(stream)
    }

    fn status(&self) -> TransportStatus {
        self.inner.status.borrow().clone()
    }

    fn events(&self) -> BoxStream<'static, TransportEvent> {
        let rx = self.inner.events.subscribe();
        stream::unfold(rx, |mut rx| async move {
            match rx.recv().await {
                Ok(ev) => Some((ev, rx)),
                Err(_) => None,
            }
        })
        .boxed()
    }
}
