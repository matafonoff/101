#[cfg(test)]
mod tests {
    use prost::Message;

    use crate::game101::common::{Card, CardId, GameId, Rank, RoomId, Suit, UserId};
    use crate::game101::device_key::{
        RegisterDeviceKeyRequest, Signature, SignatureAlgorithm,
    };
    use crate::game101::envelope::HeartbeatResponse;
    use crate::game101::error::{ErrorCode, ErrorResponse};
    use crate::game101::friend::FriendListResponse;
    use crate::game101::game::{
        CardPlayedEvent, CardsDrawnEvent, GameCommandRequest, GameEvent, GameEventBatch,
        PlayCardCommand, RoundStartedEvent,
    };
    use crate::game101::room::{
        RoomConfig, RoomSeat, RoomSnapshot, RoomStatus, RoomVisibility,
    };
    use crate::game101::user::{AuthRequest, AuthResponse, UserKind, UserProfile};
    use crate::{ClientEnvelope, ServerEnvelope, SignedClientEnvelope, SignedServerEnvelope};

    fn user_id(v: &str) -> UserId {
        UserId { value: v.into() }
    }

    fn room_id(v: &str) -> RoomId {
        RoomId { value: v.into() }
    }

    fn game_id(v: &str) -> GameId {
        GameId { value: v.into() }
    }

    fn card(id: &str, suit: i32, rank: i32) -> Card {
        Card {
            id: Some(CardId { value: id.into() }),
            suit,
            rank,
        }
    }

    fn dummy_sig() -> Signature {
        Signature {
            key_id: "ed25519:test-key".into(),
            algorithm: SignatureAlgorithm::Ed25519 as i32,
            value: vec![0u8; 64],
        }
    }

    #[test]
    fn client_envelope_auth_roundtrip() {
        let env = ClientEnvelope {
            request_id: "req-1".into(),
            session_id: "sess-1".into(),
            sequence: 1,
            client_time_ms: 12345,
            key_id: "ed25519:k1".into(),
            payload: Some(crate::game101::envelope::client_envelope::Payload::Auth(
                AuthRequest {
                    device_id: "device-abc".into(),
                    preferred_username: Some("alice".into()),
                    display_name: None,
                },
            )),
        };

        let bytes = env.encode_to_vec();
        let decoded = ClientEnvelope::decode(bytes.as_slice()).unwrap();
        assert_eq!(env, decoded);
    }

    #[test]
    fn server_envelope_error_roundtrip() {
        let env = ServerEnvelope {
            request_id: "req-2".into(),
            session_id: "sess-2".into(),
            sequence: 5,
            server_time_ms: 99999,
            key_id: "ed25519:srv-1".into(),
            payload: Some(crate::game101::envelope::server_envelope::Payload::Error(
                ErrorResponse {
                    code: ErrorCode::InvalidCommand as i32,
                    message: "bad command".into(),
                    retryable: false,
                },
            )),
        };

        let bytes = env.encode_to_vec();
        let decoded = ServerEnvelope::decode(bytes.as_slice()).unwrap();
        assert_eq!(env, decoded);
    }

    #[test]
    fn server_envelope_heartbeat_roundtrip() {
        let env = ServerEnvelope {
            request_id: "hb-1".into(),
            session_id: "".into(),
            sequence: 0,
            server_time_ms: 1_000_000,
            key_id: "".into(),
            payload: Some(
                crate::game101::envelope::server_envelope::Payload::Heartbeat(
                    HeartbeatResponse {
                        server_time_ms: 1_000_000,
                    },
                ),
            ),
        };

        let bytes = env.encode_to_vec();
        let decoded = ServerEnvelope::decode(bytes.as_slice()).unwrap();
        assert_eq!(env, decoded);
    }

    #[test]
    fn signed_client_envelope_roundtrip() {
        let inner = ClientEnvelope {
            request_id: "req-signed".into(),
            session_id: "sess-x".into(),
            sequence: 10,
            client_time_ms: 9999,
            key_id: "ed25519:dev-key".into(),
            payload: None,
        };
        let signed = SignedClientEnvelope {
            envelope: Some(inner),
            signature: Some(dummy_sig()),
        };

        let bytes = signed.encode_to_vec();
        let decoded = SignedClientEnvelope::decode(bytes.as_slice()).unwrap();
        assert_eq!(signed, decoded);
    }

    #[test]
    fn signed_server_envelope_roundtrip() {
        let inner = ServerEnvelope {
            request_id: "req-signed-s".into(),
            session_id: "sess-s".into(),
            sequence: 7,
            server_time_ms: 42000,
            key_id: "ed25519:srv-key".into(),
            payload: None,
        };
        let signed = SignedServerEnvelope {
            envelope: Some(inner),
            signature: Some(dummy_sig()),
        };

        let bytes = signed.encode_to_vec();
        let decoded = SignedServerEnvelope::decode(bytes.as_slice()).unwrap();
        assert_eq!(signed, decoded);
    }

    #[test]
    fn error_codes_security_variants() {
        assert_eq!(ErrorCode::InvalidSignature as i32, 20);
        assert_eq!(ErrorCode::UnknownKey as i32, 21);
        assert_eq!(ErrorCode::RevokedKey as i32, 22);
        assert_eq!(ErrorCode::ReplayDetected as i32, 23);
        assert_eq!(ErrorCode::StaleTimestamp as i32, 24);
        assert_eq!(ErrorCode::SequenceConflict as i32, 25);
        assert_eq!(ErrorCode::InsecureTransportForbidden as i32, 26);
    }

    #[test]
    fn register_device_key_payload_roundtrip() {
        let env = ClientEnvelope {
            request_id: "req-reg".into(),
            session_id: "sess-reg".into(),
            sequence: 1,
            client_time_ms: 100,
            key_id: "".into(),
            payload: Some(
                crate::game101::envelope::client_envelope::Payload::RegisterDeviceKey(
                    RegisterDeviceKeyRequest {
                        public_key: vec![1u8; 32],
                        algorithm: SignatureAlgorithm::Ed25519 as i32,
                    },
                ),
            ),
        };

        let bytes = env.encode_to_vec();
        let decoded = ClientEnvelope::decode(bytes.as_slice()).unwrap();
        assert_eq!(env, decoded);
    }

    #[test]
    fn room_snapshot_roundtrip() {
        let snapshot = RoomSnapshot {
            room_id: Some(room_id("room-1")),
            config: Some(RoomConfig {
                visibility: RoomVisibility::Public as i32,
                max_players: 4,
                password: None,
            }),
            status: RoomStatus::Waiting as i32,
            seats: vec![
                RoomSeat {
                    seat_index: 1,
                    user_id: Some(user_id("u-1")),
                    display_name: "Alice".into(),
                    is_bot: false,
                    is_spectator: false,
                    total_score: 0,
                    is_eliminated: false,
                    is_ready: false,
                    player_uuid: None,
                },
                RoomSeat {
                    seat_index: 2,
                    user_id: Some(user_id("u-2")),
                    display_name: "Bot".into(),
                    is_bot: true,
                    is_spectator: false,
                    total_score: 42,
                    is_eliminated: false,
                    is_ready: false,
                    player_uuid: Some("player-uuid-2".into()),
                },
            ],
            host_user_id: Some(user_id("u-1")),
            active_game_id: Some(game_id("g-1")),
            revision: Some(crate::game101::common::Revision { value: 7 }),
            ready_check_deadline_ms: None,
        };

        let bytes = snapshot.encode_to_vec();
        let decoded = RoomSnapshot::decode(bytes.as_slice()).unwrap();
        assert_eq!(snapshot, decoded);
    }

    #[test]
    fn game_command_request_roundtrip() {
        let cmd = GameCommandRequest {
            game_id: Some(game_id("g-2")),
            expected_revision: 0,
            command: Some(
                crate::game101::game::game_command_request::Command::PlayCard(PlayCardCommand {
                    player_id: Some(user_id("u-1")),
                    card_id: Some(CardId { value: "card-7".into() }),
                    declared_suit: Some(Suit::Hearts as i32),
                }),
            ),
        };

        let bytes = cmd.encode_to_vec();
        let decoded = GameCommandRequest::decode(bytes.as_slice()).unwrap();
        assert_eq!(cmd, decoded);
    }

    #[test]
    fn game_event_batch_roundtrip() {
        let batch = GameEventBatch {
            game_id: Some(game_id("g-3")),
            sequence: 42,
            events: vec![
                GameEvent {
                    event: Some(crate::game101::game::game_event::Event::RoundStarted(
                        RoundStartedEvent {
                            round_id: "round-1".into(),
                            dealer_id: Some(user_id("u-1")),
                            opening_card: Some(card("c-1", Suit::Clubs as i32, Rank::Seven as i32)),
                            your_hand: vec![
                                card("c-2", Suit::Hearts as i32, Rank::Ace as i32),
                                card("c-3", Suit::Spades as i32, Rank::King as i32),
                            ],
                        },
                    )),
                },
                GameEvent {
                    event: Some(crate::game101::game::game_event::Event::CardPlayed(
                        CardPlayedEvent {
                            player_id: Some(user_id("u-1")),
                            card: Some(card("c-2", Suit::Hearts as i32, Rank::Ace as i32)),
                            declared_suit: None,
                        },
                    )),
                },
                GameEvent {
                    event: Some(crate::game101::game::game_event::Event::CardsDrawn(
                        CardsDrawnEvent {
                            player_id: Some(user_id("u-2")),
                            cards: vec![],
                            count: 2,
                        },
                    )),
                },
            ],
        };

        let bytes = batch.encode_to_vec();
        let decoded = GameEventBatch::decode(bytes.as_slice()).unwrap();
        assert_eq!(batch, decoded);
    }

    #[test]
    fn unknown_fields_do_not_break_decoding() {
        let env = ClientEnvelope {
            request_id: "req-unk".into(),
            session_id: "sess-unk".into(),
            sequence: 0,
            client_time_ms: 0,
            key_id: "".into(),
            payload: None,
        };

        let mut bytes = env.encode_to_vec();
        // Append a field with tag 999 (varint wire type 0) and value 1 — unknown to this message.
        let tag: u64 = (999 << 3) | 0;
        let mut tag_bytes = Vec::new();
        let mut v = tag;
        loop {
            let byte = (v & 0x7F) as u8;
            v >>= 7;
            if v != 0 {
                tag_bytes.push(byte | 0x80);
            } else {
                tag_bytes.push(byte);
                break;
            }
        }
        bytes.extend_from_slice(&tag_bytes);
        bytes.push(1u8);

        let decoded = ClientEnvelope::decode(bytes.as_slice()).unwrap();
        assert_eq!(decoded.request_id, "req-unk");
    }

    #[test]
    fn friend_list_response_roundtrip() {
        let resp = FriendListResponse {
            friends: vec![UserProfile {
                id: Some(user_id("u-10")),
                username: "bob".into(),
                display_name: "Bob".into(),
                kind: UserKind::Human as i32,
                avatar_item_id: None,
            }],
            incoming_requests: vec![],
            outgoing_requests: vec![],
        };

        let bytes = resp.encode_to_vec();
        let decoded = FriendListResponse::decode(bytes.as_slice()).unwrap();
        assert_eq!(resp, decoded);
    }

    #[test]
    fn auth_response_roundtrip() {
        let resp = AuthResponse {
            session_id: "new-sess".into(),
            profile: Some(UserProfile {
                id: Some(user_id("u-42")),
                username: "charlie".into(),
                display_name: "Charlie".into(),
                kind: UserKind::Human as i32,
                avatar_item_id: Some("hat-01".into()),
            }),
        };

        let bytes = resp.encode_to_vec();
        let decoded = AuthResponse::decode(bytes.as_slice()).unwrap();
        assert_eq!(resp, decoded);
    }
}
