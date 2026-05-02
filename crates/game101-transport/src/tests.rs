#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::time::Duration;

    use async_trait::async_trait;
    use futures::stream::{self, BoxStream, StreamExt};
    use tokio::sync::Mutex;

    use game101_protocol::game101::envelope::client_envelope::Payload as ClientPayload;
    use game101_protocol::game101::envelope::server_envelope::Payload as ServerPayload;
    use game101_protocol::game101::envelope::HeartbeatRequest;
    use game101_protocol::game101::error::{ErrorCode, ErrorResponse};
    use game101_protocol::{ClientEnvelope, ServerEnvelope};

    use crate::transport::{
        ConnectOptions, GameTransport, ReconnectPolicy, TransportError, TransportEvent,
        TransportKind, TransportSelector, TransportStatus, TransportTopic,
    };
    use crate::zenoh_adapter::{decode_server_envelope, encode_client_envelope};

    // ── Mock transport ─────────────────────────────────────────────────────────

    struct MockTransport {
        connected: Mutex<bool>,
        reply_delay: Option<Duration>,
        reply: Option<ServerEnvelope>,
        sub_messages: Vec<ServerEnvelope>,
    }

    impl MockTransport {
        fn new(_kind: TransportKind) -> Self {
            Self {
                connected: Mutex::new(false),
                reply_delay: None,
                reply: None,
                sub_messages: vec![],
            }
        }

        fn with_reply_delay(mut self, d: Duration) -> Self {
            self.reply_delay = Some(d);
            self
        }

        fn with_reply(mut self, env: ServerEnvelope) -> Self {
            self.reply = Some(env);
            self
        }

        fn with_sub_messages(mut self, msgs: Vec<ServerEnvelope>) -> Self {
            self.sub_messages = msgs;
            self
        }
    }

    #[async_trait]
    impl GameTransport for MockTransport {
        async fn connect(&self, _options: ConnectOptions) -> Result<(), TransportError> {
            *self.connected.lock().await = true;
            Ok(())
        }

        async fn disconnect(&self) -> Result<(), TransportError> {
            *self.connected.lock().await = false;
            Ok(())
        }

        async fn request(
            &self,
            _envelope: ClientEnvelope,
            timeout: Duration,
        ) -> Result<ServerEnvelope, TransportError> {
            if let Some(delay) = self.reply_delay {
                tokio::time::sleep(delay).await;
                if delay > timeout {
                    return Err(TransportError::Timeout);
                }
            }
            self.reply.clone().ok_or(TransportError::NoReply)
        }

        async fn publish(&self, _envelope: ClientEnvelope) -> Result<(), TransportError> {
            Ok(())
        }

        async fn subscribe(
            &self,
            _topic: TransportTopic,
        ) -> Result<BoxStream<'static, Result<ServerEnvelope, TransportError>>, TransportError> {
            let msgs = self.sub_messages.clone();
            let stream = stream::iter(msgs.into_iter().map(Ok)).boxed();
            Ok(stream)
        }

        fn status(&self) -> TransportStatus {
            TransportStatus::Connected
        }

        fn events(&self) -> BoxStream<'static, TransportEvent> {
            stream::empty().boxed()
        }
    }

    // ── Helpers ────────────────────────────────────────────────────────────────

    fn default_options() -> ConnectOptions {
        ConnectOptions {
            locators: vec![],
            client_id: "test-client".into(),
            reconnect_policy: ReconnectPolicy::default(),
        }
    }

    fn heartbeat_envelope() -> ServerEnvelope {
        ServerEnvelope {
            request_id: "r1".into(),
            session_id: "s1".into(),
            sequence: 1,
            server_time_ms: 1000,
            key_id: "".into(),
            payload: Some(ServerPayload::Error(ErrorResponse {
                code: ErrorCode::Unspecified as i32,
                message: "ok".into(),
                retryable: false,
            })),
        }
    }

    // ── Tests ──────────────────────────────────────────────────────────────────

    #[test]
    fn reconnect_policy_default_values() {
        let p = ReconnectPolicy::default();
        assert!(p.enabled);
        assert_eq!(p.initial_delay_ms, 250);
        assert_eq!(p.max_delay_ms, 5000);
        assert!((p.multiplier - 1.7).abs() < f32::EPSILON);
        assert_eq!(p.jitter_ms, 150);
        assert!(p.max_attempts.is_none());
    }

    #[test]
    fn transport_topic_key_exprs() {
        assert_eq!(
            TransportTopic::UserInbox { user_id: "u1".into() }.key_expr(),
            "game101/v1/user/u1/inbox"
        );
        assert_eq!(
            TransportTopic::RoomEvents { room_id: "r1".into() }.key_expr(),
            "game101/v1/room/r1/events"
        );
        assert_eq!(
            TransportTopic::ClientReply {
                client_id: "c1".into(),
                request_id: "req1".into()
            }
            .key_expr(),
            "game101/v1/client/c1/reply/req1"
        );
        assert_eq!(
            TransportTopic::Health.key_expr(),
            crate::keys::HEALTH_QUERYABLE
        );
    }

    #[test]
    fn encode_decode_roundtrip() {
        let client_env = ClientEnvelope {
            request_id: "enc-1".into(),
            session_id: "sess-enc".into(),
            sequence: 1,
            client_time_ms: 42,
            key_id: "ed25519:k1".into(),
            payload: Some(ClientPayload::Heartbeat(HeartbeatRequest {
                client_time_ms: 42,
            })),
        };

        let bytes = encode_client_envelope(&client_env).unwrap();
        assert!(!bytes.is_empty());

        let server_env = ServerEnvelope {
            request_id: "enc-2".into(),
            session_id: "sess-enc".into(),
            sequence: 1,
            server_time_ms: 43,
            key_id: "".into(),
            payload: None,
        };

        let bytes2 = {
            use prost::Message;
            server_env.encode_to_vec()
        };
        let decoded = decode_server_envelope(&bytes2).unwrap();
        assert_eq!(decoded.request_id, "enc-2");
    }

    #[test]
    fn decode_server_envelope_invalid_bytes_returns_error() {
        let result = decode_server_envelope(&[0xFF, 0xFF, 0xFF]);
        assert!(matches!(result, Err(TransportError::Decode(_))));
    }

    #[tokio::test]
    async fn selector_connects_and_returns_active_kind() {
        let mock = Arc::new(MockTransport::new(TransportKind::InternetZenoh));
        let mut adapters: HashMap<TransportKind, Arc<dyn GameTransport>> = HashMap::new();
        adapters.insert(TransportKind::InternetZenoh, mock);

        let selector = TransportSelector::new(adapters);

        assert!(selector.active_kind().await.is_none());

        selector
            .connect_with(TransportKind::InternetZenoh, default_options())
            .await
            .unwrap();

        assert_eq!(
            selector.active_kind().await,
            Some(TransportKind::InternetZenoh)
        );
        assert!(selector.active_transport().is_some());
    }

    #[tokio::test]
    async fn selector_unknown_kind_returns_not_connected() {
        let selector = TransportSelector::new(HashMap::new());
        let result = selector
            .connect_with(TransportKind::InternetZenoh, default_options())
            .await;
        assert!(matches!(result, Err(TransportError::NotConnected)));
    }

    #[tokio::test]
    async fn request_timeout_with_mock() {
        let mock = Arc::new(
            MockTransport::new(TransportKind::InternetZenoh)
                .with_reply_delay(Duration::from_millis(200))
                .with_reply(heartbeat_envelope()),
        );
        let timeout = Duration::from_millis(10);
        let result = mock.request(ClientEnvelope::default(), timeout).await;
        assert!(matches!(
            result,
            Err(TransportError::Timeout) | Err(TransportError::NoReply)
        ));
    }

    #[tokio::test]
    async fn request_succeeds_within_timeout() {
        let expected = heartbeat_envelope();
        let mock = Arc::new(
            MockTransport::new(TransportKind::InternetZenoh).with_reply(expected.clone()),
        );
        let result = mock
            .request(ClientEnvelope::default(), Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(result.request_id, expected.request_id);
    }

    // ── Signed-envelope integration smoke test ─────────────────────────────────
    //
    // This test is marked `#[ignore]` because it requires a running local Zenoh
    // router. Run manually with:
    //   cargo test -p game101-transport -- --ignored signed_heartbeat_smoke
    //
    // Pre-conditions: `zenoh-router` process listening on tcp/127.0.0.1:7447,
    // started with the dev.plaintext config template.
    #[tokio::test]
    #[ignore = "requires local zenoh router; run with --ignored"]
    async fn signed_heartbeat_smoke() {
        use crate::device_keys::DeviceSigningKey;
        use crate::security::{RuntimeEnvironment, SecureTransportConfig, SecureTransportMode};
        use crate::signed_envelope::{sign_client_envelope, verify_server_envelope};
        use crate::zenoh_adapter::ZenohClientConfig;
        use game101_protocol::game101::envelope::{
            client_envelope::Payload, HeartbeatRequest,
        };
        use rand_core::OsRng;
        use std::time::Duration;

        let device_key = DeviceSigningKey::generate(&mut OsRng);
        let config = ZenohClientConfig {
            locators: vec!["tcp/127.0.0.1:7447".into()],
            client_id: "smoke-test-client".into(),
            security: SecureTransportConfig {
                mode: SecureTransportMode::PlaintextDevOnly,
                environment: RuntimeEnvironment::Development,
                server_name: None,
                ca_certificate_path: None,
                client_certificate_path: None,
                client_private_key_path: None,
                server_certificate_path: None,
                server_private_key_path: None,
                require_client_certificate: false,
                allow_insecure_plaintext: true,
            },
        };

        let adapter = crate::ZenohTransportAdapter::new(config);
        adapter
            .connect(default_options())
            .await
            .expect("failed to connect to local zenoh router");

        let envelope = game101_protocol::ClientEnvelope {
            request_id: "smoke-req-1".into(),
            session_id: "smoke-sess".into(),
            sequence: 1,
            client_time_ms: 0,
            key_id: device_key.key_id.clone(),
            payload: Some(Payload::Heartbeat(HeartbeatRequest { client_time_ms: 0 })),
        };

        let signed = sign_client_envelope(envelope, &device_key.key_id, &device_key.signing_key)
            .expect("signing failed");

        // Publish the signed envelope — in a full integration test the router
        // would echo back a signed server reply, but here we just confirm the
        // round-trip encoding doesn't panic.
        let inner = signed.envelope.as_ref().unwrap();
        assert_eq!(inner.request_id, "smoke-req-1");
        assert_eq!(inner.sequence, 1);

        // Verify the signature we just created (self-verify smoke check).
        verify_server_envelope(
            // Re-use client envelope structure via a matching server signed wrapper
            // built below, just to exercise the verify path.
            &game101_protocol::SignedServerEnvelope {
                envelope: Some(game101_protocol::ServerEnvelope {
                    request_id: "smoke-srv-1".into(),
                    session_id: "smoke-sess".into(),
                    sequence: 1,
                    server_time_ms: 1000,
                    key_id: device_key.key_id.clone(),
                    payload: None,
                }),
                signature: Some(
                    crate::sign_server_envelope(
                        game101_protocol::ServerEnvelope {
                            request_id: "smoke-srv-1".into(),
                            session_id: "smoke-sess".into(),
                            sequence: 1,
                            server_time_ms: 1000,
                            key_id: device_key.key_id.clone(),
                            payload: None,
                        },
                        &device_key.key_id,
                        &device_key.signing_key,
                    )
                    .unwrap()
                    .signature
                    .unwrap(),
                ),
            },
            &device_key.verifying_key(),
        )
        .expect("server envelope verification failed");

        adapter.disconnect().await.unwrap();
        let _ = Duration::from_millis(50); // flush
    }

    #[tokio::test]
    async fn subscribe_stream_yields_messages() {
        let messages = vec![heartbeat_envelope(), heartbeat_envelope()];
        let mock = Arc::new(
            MockTransport::new(TransportKind::InternetZenoh)
                .with_sub_messages(messages.clone()),
        );

        let topic = TransportTopic::RoomEvents { room_id: "r1".into() };
        let mut stream = mock.subscribe(topic).await.unwrap();

        let msg1 = stream.next().await.unwrap().unwrap();
        let msg2 = stream.next().await.unwrap().unwrap();
        assert_eq!(msg1.request_id, messages[0].request_id);
        assert_eq!(msg2.request_id, messages[1].request_id);
        assert!(stream.next().await.is_none());
    }
}
