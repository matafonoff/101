// Stage 12 — Online client: wraps the transport layer and exposes typed methods to
// the Tauri command layer. Angular must not import or know about zenoh.

use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use prost::Message;
use thiserror::Error;
use tokio::sync::RwLock;
use uuid::Uuid;

use game101_protocol::game101::envelope::{
    ClientEnvelope, HeartbeatRequest, ResumeSessionRequest, ServerEnvelope,
};
use game101_protocol::game101::envelope::client_envelope::Payload as CPayload;
use game101_protocol::game101::envelope::server_envelope::Payload as SPayload;
use game101_protocol::game101::friend::{
    GetFriendsRequest, RespondFriendRequest, SendFriendRequest,
};
use game101_protocol::game101::room::{
    CreateRoomRequest, JoinRoomRequest, LeaveRoomRequest, ListPublicRoomsRequest,
    RoomConfig, RoomVisibility, SetReadyRequest, StartRoomGameRequest, SubscribeRoomRequest,
};
use game101_protocol::game101::user::{AuthRequest, SearchUsersRequest};
use game101_transport::{
    ConnectOptions, GameTransport, ReconnectPolicy, TransportError, TransportKind,
    TransportSelector, TransportStatus, TransportTopic,
};

// ─────────────────────────────────────────────────────────────────────────────
// Errors
// ─────────────────────────────────────────────────────────────────────────────

// #region agent log
const AGENT_DEBUG_LOG: &str = "/Users/stevex/src/@he3/101/.cursor/debug-c318cc.log";

fn agent_debug_ndjson(hypothesis_id: &str, location: &str, message: &str, data: serde_json::Value) {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let line = serde_json::json!({
        "sessionId": "c318cc",
        "hypothesisId": hypothesis_id,
        "location": location,
        "message": message,
        "data": data,
        "timestamp": ts,
        "runId": "pre-fix"
    });
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(AGENT_DEBUG_LOG) {
        let _ = writeln!(f, "{}", line);
    }
}
// #endregion

#[derive(Debug, Error)]
pub enum OnlineClientError {
    #[error("not connected")]
    NotConnected,
    #[error("not authenticated")]
    NotAuthenticated,
    #[error("transport error: {0}")]
    Transport(#[from] TransportError),
    #[error("server error [{code}]: {message}")]
    Server { code: i32, message: String },
    #[error("unexpected response")]
    UnexpectedResponse,
}

// ─────────────────────────────────────────────────────────────────────────────
// DTOs (used as Tauri command parameters / return types)
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthRequestDto {
    pub device_id: String,
    pub preferred_username: Option<String>,
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserProfileDto {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub avatar_item_id: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateRoomDto {
    pub max_players: u32,
    pub public: bool,
    pub password: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomSnapshotDto {
    pub room_id: String,
    pub status: String,
    pub seat_count: usize,
    pub max_players: u32,
    pub host_user_id: String,
    pub seats: Vec<RoomSeatDto>,
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub ready_check_deadline_ms: Option<i64>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomListItemDto {
    pub room_id: String,
    pub host_user_id: String,
    pub max_players: u32,
    pub seat_count: usize,
    pub open_seat_count: usize,
    pub status: String,
    pub seats: Vec<RoomSeatDto>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomSeatDto {
    pub seat_index: u32,
    pub user_id: Option<String>,
    pub display_name: String,
    pub is_bot: bool,
    pub is_spectator: bool,
    pub difficulty: Option<String>,
    #[serde(default)]
    pub is_ready: bool,
    /// Internal game-engine player UUID; present only while game is in progress.
    pub player_uuid: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JoinRoomDto {
    pub room_id: String,
    pub password: Option<String>,
    pub as_spectator: bool,
    pub seat_index: Option<u32>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OnlineGameCommandDto {
    PlayCard { card_id: String, declared_suit: Option<String> },
    DrawCard,
    EndTurn,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeSessionDto {
    pub session_id: String,
    pub resumed: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchUsersDto {
    pub query: String,
    pub limit: u32,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendListDto {
    pub friends: Vec<UserProfileDto>,
    pub incoming_requests: Vec<UserProfileDto>,
    pub outgoing_requests: Vec<UserProfileDto>,
}

// ─────────────────────────────────────────────────────────────────────────────
// Session state
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct OnlineSession {
    pub user_id: String,
    pub session_id: String,
    pub sequence: u64,
}

impl OnlineSession {
    pub fn next_sequence(&mut self) -> u64 {
        self.sequence += 1;
        self.sequence
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// OnlineClient
// ─────────────────────────────────────────────────────────────────────────────

pub struct OnlineClient {
    transports: TransportSelector,
    session: RwLock<Option<OnlineSession>>,
    active_room_id: RwLock<Option<String>>,
    request_timeout: Duration,
}

impl OnlineClient {
    /// Map a pushed `ServerEnvelope` from the room-events zenoh stream to a UI DTO (Tauri emits JSON).
    pub fn room_snapshot_dto_from_server_envelope(
        response: ServerEnvelope,
    ) -> Result<RoomSnapshotDto, OnlineClientError> {
        match response.payload {
            Some(SPayload::RoomSnapshot(snap)) => Ok(RoomSnapshotDto {
                room_id: snap.room_id.as_ref().map(|r| r.value.clone()).unwrap_or_default(),
                status: format!("{:?}", snap.status),
                seat_count: snap.seats.iter().filter(|s| s.user_id.is_some() && !s.is_spectator).count(),
                max_players: snap.config.as_ref().map(|cfg| cfg.max_players).unwrap_or(0),
                host_user_id: snap.host_user_id.as_ref().map(|u| u.value.clone()).unwrap_or_default(),
                seats: snap
                    .seats
                    .iter()
                    .map(|seat| RoomSeatDto {
                        seat_index: seat.seat_index,
                        user_id: seat.user_id.as_ref().map(|u| u.value.clone()),
                        display_name: seat.display_name.clone(),
                        is_bot: seat.is_bot,
                        is_spectator: seat.is_spectator,
                        difficulty: None,
                        is_ready: seat.is_ready,
                        player_uuid: seat.player_uuid.clone(),
                    })
                    .collect(),
                revision: snap.revision.as_ref().map(|r| r.value).unwrap_or(0),
                ready_check_deadline_ms: snap.ready_check_deadline_ms,
            }),
            Some(SPayload::Error(err)) => Err(OnlineClientError::Server {
                code: err.code,
                message: err.message,
            }),
            _ => Err(OnlineClientError::UnexpectedResponse),
        }
    }

    pub fn new(transports: TransportSelector) -> Arc<Self> {
        Arc::new(Self {
            transports,
            session: RwLock::new(None),
            active_room_id: RwLock::new(None),
            request_timeout: Duration::from_secs(10),
        })
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.request_timeout = timeout;
        self
    }

    // ── Transport lifecycle ───────────────────────────────────────────────────

    pub async fn connect(
        &self,
        kind: TransportKind,
        options: ConnectOptions,
    ) -> Result<(), OnlineClientError> {
        self.transports.connect_with(kind, options).await?;
        Ok(())
    }

    /// Verifies the game server responds on the transport (Zenoh session alone is not enough).
    pub async fn ping_server(&self) -> Result<(), OnlineClientError> {
        let client_time_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let envelope = self.build_envelope(
            "",
            CPayload::Heartbeat(HeartbeatRequest { client_time_ms }),
        );
        let response = self.request(envelope).await?;
        match response.payload {
            Some(SPayload::Heartbeat(_)) => Ok(()),
            Some(SPayload::Error(err)) => Err(OnlineClientError::Server {
                code: err.code,
                message: err.message,
            }),
            _ => Err(OnlineClientError::UnexpectedResponse),
        }
    }

    pub async fn disconnect(&self) -> Result<(), OnlineClientError> {
        if let Some(transport) = self.transports.active_transport() {
            transport.disconnect().await?;
        }
        *self.session.write().await = None;
        *self.active_room_id.write().await = None;
        Ok(())
    }

    pub fn status(&self) -> TransportStatus {
        self.transports
            .active_transport()
            .map(|t| t.status())
            .unwrap_or(TransportStatus::Disconnected)
    }

    // ── Auth ──────────────────────────────────────────────────────────────────

    pub async fn auth_guest(&self, request: AuthRequestDto) -> Result<UserProfileDto, OnlineClientError> {
        let envelope = self.build_envelope("", CPayload::Auth(AuthRequest {
            device_id: request.device_id,
            preferred_username: request.preferred_username,
            display_name: request.display_name,
        }));

        let response = self.request(envelope).await?;

        match response.payload {
            Some(SPayload::Auth(auth_resp)) => {
                let profile = auth_resp.profile.ok_or(OnlineClientError::UnexpectedResponse)?;
                let user_id = profile.id.as_ref().map(|u| u.value.clone()).unwrap_or_default();

                let session = OnlineSession {
                    user_id: user_id.clone(),
                    session_id: response.session_id.clone(),
                    sequence: 0,
                };
                *self.session.write().await = Some(session);

                Ok(UserProfileDto {
                    id: user_id,
                    username: profile.username,
                    display_name: profile.display_name,
                    avatar_item_id: profile.avatar_item_id.filter(|s| !s.is_empty()),
                })
            }
            Some(SPayload::Error(err)) => Err(OnlineClientError::Server {
                code: err.code,
                message: err.message,
            }),
            _ => Err(OnlineClientError::UnexpectedResponse),
        }
    }

    // ── Room ──────────────────────────────────────────────────────────────────

    pub async fn create_room(&self, request: CreateRoomDto) -> Result<RoomSnapshotDto, OnlineClientError> {
        let session_id = self.session_id().await?;
        let visibility = if request.public {
            RoomVisibility::Public
        } else {
            RoomVisibility::Private
        };

        let envelope = self.build_envelope(&session_id, CPayload::CreateRoom(CreateRoomRequest {
            config: Some(RoomConfig {
                visibility: visibility as i32,
                max_players: request.max_players,
                password: request.password,
            }),
        }));

        let response = self.request(envelope).await?;
        let snapshot = self.extract_room_snapshot(response)?;
        // Set active_room_id so leave/start_game work after creating a room.
        *self.active_room_id.write().await = Some(snapshot.room_id.clone());
        // #region agent log
        let active_rid = self.active_room_id.read().await.clone();
        let session_ok = self.session.read().await.is_some();
        agent_debug_ndjson(
            "H1",
            "client.rs:create_room:after_snapshot_post_fix",
            "state after create_room (with fix)",
            serde_json::json!({
                "roomIdFromSnapshot": snapshot.room_id,
                "activeRoomIdSet": active_rid.is_some(),
                "activeRoomId": active_rid,
                "sessionPresent": session_ok
            }),
        );
        // #endregion
        Ok(snapshot)
    }

    pub async fn list_public_rooms(&self) -> Result<Vec<RoomListItemDto>, OnlineClientError> {
        let session_id = self.session_id().await.unwrap_or_default();
        let envelope = self.build_envelope(&session_id, CPayload::ListPublicRooms(
            ListPublicRoomsRequest { limit: 20, cursor: None },
        ));
        let response = self.request(envelope).await?;

        match response.payload {
            Some(SPayload::ListPublicRooms(list)) => {
                Ok(list.rooms.into_iter().map(|r| RoomListItemDto {
                    room_id: r.room_id.as_ref().map(|id| id.value.clone()).unwrap_or_default(),
                    host_user_id: r.host_user_id.as_ref().map(|id| id.value.clone()).unwrap_or_default(),
                    max_players: r.config.as_ref().map(|c| c.max_players).unwrap_or(4),
                    seat_count: r.seats.iter().filter(|s| s.user_id.is_some() && !s.is_spectator).count(),
                    open_seat_count: r.seats.iter().filter(|s| s.user_id.is_none() && !s.is_spectator).count(),
                    status: format!("{:?}", r.status),
                    seats: r.seats.into_iter().map(|seat| RoomSeatDto {
                        seat_index: seat.seat_index,
                        user_id: seat.user_id.map(|u| u.value),
                        display_name: seat.display_name,
                        is_bot: seat.is_bot,
                        is_spectator: seat.is_spectator,
                        difficulty: None,
                        is_ready: seat.is_ready,
                        player_uuid: seat.player_uuid,
                    }).collect(),
                }).collect())
            }
            Some(SPayload::Error(err)) => Err(OnlineClientError::Server { code: err.code, message: err.message }),
            _ => Err(OnlineClientError::UnexpectedResponse),
        }
    }

    pub async fn join_room(&self, request: JoinRoomDto) -> Result<RoomSnapshotDto, OnlineClientError> {
        let session_id = self.session_id().await?;
        let envelope = self.build_envelope(&session_id, CPayload::JoinRoom(JoinRoomRequest {
            room_id: Some(game101_protocol::game101::common::RoomId { value: request.room_id.clone() }),
            password: request.password,
            as_spectator: request.as_spectator,
            seat_index: request.seat_index,
        }));

        let response = self.request(envelope).await?;
        let snapshot = self.extract_room_snapshot(response)?;
        *self.active_room_id.write().await = Some(request.room_id);
        Ok(snapshot)
    }

    pub async fn leave_room(&self) -> Result<(), OnlineClientError> {
        // #region agent log
        let active_rid = self.active_room_id.read().await.clone();
        let session_ok = self.session.read().await.is_some();
        agent_debug_ndjson(
            "H1",
            "client.rs:leave_room:entry",
            "before session/active checks",
            serde_json::json!({
                "activeRoomIdSet": active_rid.is_some(),
                "activeRoomId": active_rid,
                "sessionPresent": session_ok
            }),
        );
        // #endregion
        let session_id = self.session_id().await?;
        let room_id = self.active_room_id.read().await.clone()
            .ok_or(OnlineClientError::NotAuthenticated)?;

        let envelope = self.build_envelope(&session_id, CPayload::LeaveRoom(LeaveRoomRequest {
            room_id: Some(game101_protocol::game101::common::RoomId { value: room_id }),
        }));

        let response = self.request(envelope).await?;
        match response.payload {
            None => {
                *self.active_room_id.write().await = None;
                Ok(())
            }
            Some(SPayload::Error(err)) => Err(OnlineClientError::Server { code: err.code, message: err.message }),
            _ => {
                *self.active_room_id.write().await = None;
                Ok(())
            }
        }
    }

    pub async fn start_room_game(&self) -> Result<RoomSnapshotDto, OnlineClientError> {
        // #region agent log
        let active_rid = self.active_room_id.read().await.clone();
        let session_ok = self.session.read().await.is_some();
        agent_debug_ndjson(
            "H1",
            "client.rs:start_room_game:entry",
            "before session/active checks",
            serde_json::json!({
                "activeRoomIdSet": active_rid.is_some(),
                "activeRoomId": active_rid,
                "sessionPresent": session_ok
            }),
        );
        // #endregion
        let session_id = self.session_id().await?;
        let room_id = self.active_room_id.read().await.clone()
            .ok_or(OnlineClientError::NotAuthenticated)?;

        let envelope = self.build_envelope(&session_id, CPayload::StartRoomGame(StartRoomGameRequest {
            room_id: Some(game101_protocol::game101::common::RoomId { value: room_id }),
        }));

        let response = self.request(envelope).await?;
        self.extract_room_snapshot(response)
    }

    pub async fn set_ready(&self) -> Result<RoomSnapshotDto, OnlineClientError> {
        let session_id = self.session_id().await?;
        let room_id = self.active_room_id.read().await.clone()
            .ok_or(OnlineClientError::NotAuthenticated)?;

        let envelope = self.build_envelope(&session_id, CPayload::SetReady(SetReadyRequest {
            room_id: Some(game101_protocol::game101::common::RoomId { value: room_id }),
        }));

        let response = self.request(envelope).await?;
        self.extract_room_snapshot(response)
    }

    /// Signal readiness to start the next round (fire-and-forget; no reply payload).
    pub async fn confirm_next_round(&self) -> Result<(), OnlineClientError> {
        use game101_protocol::game101::room::ConfirmNextRoundRequest;

        let session_id = self.session_id().await?;
        let room_id = self.active_room_id.read().await.clone()
            .ok_or(OnlineClientError::NotAuthenticated)?;

        let envelope = self.build_envelope(&session_id, CPayload::ConfirmNextRound(ConfirmNextRoundRequest {
            room_id: Some(game101_protocol::game101::common::RoomId { value: room_id }),
        }));

        let _response = self.request(envelope).await?;
        Ok(())
    }

    // ── Game commands ─────────────────────────────────────────────────────────

    pub async fn submit_game_command(
        &self,
        command: OnlineGameCommandDto,
    ) -> Result<(), OnlineClientError> {
        let session_id = self.session_id().await?;
        let room_id = self.active_room_id.read().await.clone()
            .ok_or(OnlineClientError::NotAuthenticated)?;

        use game101_protocol::game101::game::{
            DrawCardCommand, EndTurnCommand, GameCommandRequest, PlayCardCommand,
        };

        let game_command = match command {
            OnlineGameCommandDto::PlayCard { card_id, declared_suit } => {
                use game101_protocol::game101::common::{CardId, Suit};
                let suit = declared_suit.as_deref().and_then(|s| match s.to_ascii_lowercase().as_str() {
                    "spades"   => Some(Suit::Spades as i32),
                    "hearts"   => Some(Suit::Hearts as i32),
                    "diamonds" => Some(Suit::Diamonds as i32),
                    "clubs"    => Some(Suit::Clubs as i32),
                    _ => None,
                });
                // #region agent log
                {
                    use std::io::Write;
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("/Users/stevex/src/@he3/101/.cursor/debug-c318cc.log") {
                        let _ = writeln!(f, "{{\"sessionId\":\"c318cc\",\"location\":\"client.rs:PlayCard\",\"message\":\"play_card command built\",\"data\":{{\"card_id\":\"{}\",\"declared_suit_in\":{},\"suit_proto\":{}}},\"timestamp\":{},\"hypothesisId\":\"SUIT\",\"runId\":\"fix\"}}", card_id, serde_json::to_string(&declared_suit).unwrap_or_default(), suit.map(|s| s.to_string()).unwrap_or_else(|| "null".to_string()), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis());
                    }
                }
                // #endregion
                game101_protocol::game101::game::game_command_request::Command::PlayCard(
                    PlayCardCommand {
                        player_id: None,
                        card_id: Some(CardId { value: card_id }),
                        declared_suit: suit,
                    }
                )
            }
            OnlineGameCommandDto::DrawCard => {
                game101_protocol::game101::game::game_command_request::Command::DrawCard(
                    DrawCardCommand { player_id: None }
                )
            }
            OnlineGameCommandDto::EndTurn => {
                game101_protocol::game101::game::game_command_request::Command::EndTurn(
                    EndTurnCommand { player_id: None }
                )
            }
        };

        let envelope = self.build_envelope(&session_id, CPayload::GameCommand(GameCommandRequest {
            game_id: Some(game101_protocol::game101::common::GameId { value: room_id }),
            expected_revision: 0,
            command: Some(game_command),
        }));

        let response = self.request(envelope).await?;
        match response.payload {
            None => Ok(()),
            Some(SPayload::Error(err)) => Err(OnlineClientError::Server { code: err.code, message: err.message }),
            _ => Ok(()),
        }
    }

    // ── Session resume ────────────────────────────────────────────────────────

    pub async fn resume_session(&self) -> Result<ResumeSessionDto, OnlineClientError> {
        let prev_id = self.session_id().await.unwrap_or_default();
        let envelope = self.build_envelope(&prev_id, CPayload::ResumeSession(
            ResumeSessionRequest { previous_session_id: prev_id.clone() },
        ));

        let response = self.request(envelope).await?;
        match response.payload {
            Some(SPayload::ResumeSession(r)) => Ok(ResumeSessionDto {
                session_id: r.session_id.clone(),
                resumed: r.resumed,
            }),
            Some(SPayload::Error(err)) => Err(OnlineClientError::Server { code: err.code, message: err.message }),
            _ => Err(OnlineClientError::UnexpectedResponse),
        }
    }

    // ── Social ────────────────────────────────────────────────────────────────

    pub async fn search_users(&self, dto: SearchUsersDto) -> Result<Vec<UserProfileDto>, OnlineClientError> {
        let session_id = self.session_id().await.unwrap_or_default();
        let envelope = self.build_envelope(&session_id, CPayload::SearchUsers(SearchUsersRequest {
            query: dto.query,
            limit: dto.limit,
        }));
        let response = self.request(envelope).await?;
        match response.payload {
            Some(SPayload::SearchUsers(r)) => Ok(r.users.into_iter().map(proto_profile_to_dto).collect()),
            Some(SPayload::Error(err)) => Err(OnlineClientError::Server { code: err.code, message: err.message }),
            _ => Err(OnlineClientError::UnexpectedResponse),
        }
    }

    pub async fn send_friend_request(&self, target_user_id: String) -> Result<FriendListDto, OnlineClientError> {
        let session_id = self.session_id().await?;
        let envelope = self.build_envelope(&session_id, CPayload::SendFriendRequest(SendFriendRequest {
            target_user_id: Some(game101_protocol::game101::common::UserId { value: target_user_id }),
        }));
        let response = self.request(envelope).await?;
        self.extract_friend_list(response)
    }

    pub async fn respond_friend_request(
        &self,
        requester_user_id: String,
        accept: bool,
    ) -> Result<FriendListDto, OnlineClientError> {
        use game101_protocol::game101::friend::FriendResponse;
        let session_id = self.session_id().await?;
        let envelope = self.build_envelope(&session_id, CPayload::RespondFriendRequest(RespondFriendRequest {
            requester_user_id: Some(game101_protocol::game101::common::UserId { value: requester_user_id }),
            response: if accept { FriendResponse::Accept as i32 } else { FriendResponse::Reject as i32 },
        }));
        let response = self.request(envelope).await?;
        self.extract_friend_list(response)
    }

    pub async fn get_friends(&self) -> Result<FriendListDto, OnlineClientError> {
        let session_id = self.session_id().await?;
        let envelope = self.build_envelope(&session_id, CPayload::GetFriends(GetFriendsRequest {}));
        let response = self.request(envelope).await?;
        self.extract_friend_list(response)
    }

    // ── Subscriptions ─────────────────────────────────────────────────────────

    /// Subscribe to room events. Returns a stream of `ServerEnvelope` bytes.
    pub async fn subscribe_room_events(
        &self,
        room_id: &str,
    ) -> Result<futures::stream::BoxStream<'static, Result<ServerEnvelope, TransportError>>, OnlineClientError> {
        let transport = self.require_transport()?;
        transport
            .subscribe(TransportTopic::RoomEvents { room_id: room_id.to_owned() })
            .await
            .map_err(OnlineClientError::Transport)
    }

    /// Subscribe to user inbox messages.
    pub async fn subscribe_user_inbox(
        &self,
        user_id: &str,
    ) -> Result<futures::stream::BoxStream<'static, Result<ServerEnvelope, TransportError>>, OnlineClientError> {
        let transport = self.require_transport()?;
        transport
            .subscribe(TransportTopic::UserInbox { user_id: user_id.to_owned() })
            .await
            .map_err(OnlineClientError::Transport)
    }

    // ── Internal helpers ──────────────────────────────────────────────────────

    async fn session_id(&self) -> Result<String, OnlineClientError> {
        self.session
            .read()
            .await
            .as_ref()
            .map(|s| s.session_id.clone())
            .ok_or(OnlineClientError::NotAuthenticated)
    }

    fn require_transport(&self) -> Result<Arc<dyn GameTransport>, OnlineClientError> {
        self.transports.active_transport().ok_or(OnlineClientError::NotConnected)
    }

    fn build_envelope(&self, session_id: &str, payload: CPayload) -> ClientEnvelope {
        ClientEnvelope {
            request_id: Uuid::new_v4().to_string(),
            session_id: session_id.to_owned(),
            sequence: 0,
            client_time_ms: 0,
            key_id: String::new(),
            payload: Some(payload),
        }
    }

    async fn request(&self, envelope: ClientEnvelope) -> Result<ServerEnvelope, OnlineClientError> {
        let transport = self.require_transport()?;
        transport
            .request(envelope, self.request_timeout)
            .await
            .map_err(OnlineClientError::Transport)
    }

    fn extract_room_snapshot(
        &self,
        response: ServerEnvelope,
    ) -> Result<RoomSnapshotDto, OnlineClientError> {
        Self::room_snapshot_dto_from_server_envelope(response)
    }

    fn extract_friend_list(&self, response: ServerEnvelope) -> Result<FriendListDto, OnlineClientError> {
        match response.payload {
            Some(SPayload::FriendList(list)) => Ok(FriendListDto {
                friends: list.friends.into_iter().map(proto_profile_to_dto).collect(),
                incoming_requests: list.incoming_requests.into_iter().map(proto_profile_to_dto).collect(),
                outgoing_requests: list.outgoing_requests.into_iter().map(proto_profile_to_dto).collect(),
            }),
            Some(SPayload::Error(err)) => Err(OnlineClientError::Server { code: err.code, message: err.message }),
            _ => Err(OnlineClientError::UnexpectedResponse),
        }
    }
}

fn proto_profile_to_dto(p: game101_protocol::game101::user::UserProfile) -> UserProfileDto {
    UserProfileDto {
        id: p.id.as_ref().map(|u| u.value.clone()).unwrap_or_default(),
        username: p.username,
        display_name: p.display_name,
        avatar_item_id: p.avatar_item_id.filter(|s| !s.is_empty()),
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use futures::stream::{self, BoxStream, StreamExt};
    use std::collections::HashMap;
    use std::sync::Mutex;
    use tokio::sync::broadcast;

    // ── Mock transport ────────────────────────────────────────────────────────

    struct MockTransport {
        /// Maps request payload variant name to a canned ServerEnvelope.
        responses: Mutex<Vec<ServerEnvelope>>,
        events: broadcast::Sender<game101_transport::TransportEvent>,
        status: Mutex<TransportStatus>,
    }

    impl MockTransport {
        fn new(responses: Vec<ServerEnvelope>) -> Arc<Self> {
            let (events, _) = broadcast::channel(16);
            Arc::new(Self {
                responses: Mutex::new(responses),
                events,
                status: Mutex::new(TransportStatus::Disconnected),
            })
        }

        fn connected(responses: Vec<ServerEnvelope>) -> Arc<Self> {
            let t = Self::new(responses);
            *t.status.lock().unwrap() = TransportStatus::Connected;
            t
        }
    }

    #[async_trait::async_trait]
    impl GameTransport for MockTransport {
        async fn connect(&self, _: ConnectOptions) -> Result<(), TransportError> {
            *self.status.lock().unwrap() = TransportStatus::Connected;
            Ok(())
        }
        async fn disconnect(&self) -> Result<(), TransportError> {
            *self.status.lock().unwrap() = TransportStatus::Disconnected;
            Ok(())
        }
        async fn request(&self, _: ClientEnvelope, _: Duration) -> Result<ServerEnvelope, TransportError> {
            let mut responses = self.responses.lock().unwrap();
            if responses.is_empty() {
                return Err(TransportError::NoReply);
            }
            Ok(responses.remove(0))
        }
        async fn publish(&self, _: ClientEnvelope) -> Result<(), TransportError> { Ok(()) }
        async fn subscribe(&self, topic: TransportTopic)
            -> Result<BoxStream<'static, Result<ServerEnvelope, TransportError>>, TransportError>
        {
            Ok(stream::empty().boxed())
        }
        fn status(&self) -> TransportStatus { self.status.lock().unwrap().clone() }
        fn events(&self) -> BoxStream<'static, game101_transport::TransportEvent> {
            let rx = self.events.subscribe();
            stream::unfold(rx, |mut rx| async move {
                match rx.recv().await { Ok(e) => Some((e, rx)), Err(_) => None }
            }).boxed()
        }
    }

    fn make_client(responses: Vec<ServerEnvelope>) -> Arc<OnlineClient> {
        let mock: Arc<dyn GameTransport> = MockTransport::connected(responses);
        let mut map = HashMap::new();
        map.insert(TransportKind::InternetZenoh, mock);
        let selector = TransportSelector::new(map);
        // Manually set active kind via connect (mock ignores it).
        let client = OnlineClient::new(selector);
        // Simulate "already connected" by setting active kind synchronously.
        // We use a separate tokio rt so we can call blocking code in tests.
        client
    }

    fn auth_response(session_id: &str, user_id: &str) -> ServerEnvelope {
        use game101_protocol::game101::user::{AuthResponse, UserProfile};
        ServerEnvelope {
            request_id: String::new(),
            session_id: session_id.to_owned(),
            sequence: 0,
            server_time_ms: 0,
            key_id: String::new(),
            payload: Some(SPayload::Auth(AuthResponse {
                session_id: session_id.to_owned(),
                profile: Some(UserProfile {
                    id: Some(game101_protocol::game101::common::UserId { value: user_id.to_owned() }),
                    username: "alice".to_owned(),
                    display_name: "Alice".to_owned(),
                    kind: 0,
                    avatar_item_id: None,
                }),
            })),
        }
    }

    #[tokio::test]
    async fn mock_transport_auth_returns_profile() {
        let client = make_client(vec![auth_response("sess-1", "user-1")]);
        // Fake active connection by patching selector.
        // Since MockTransport::connect always succeeds, use connect_with.
        client.transports.connect_with(
            TransportKind::InternetZenoh,
            ConnectOptions {
                locators: vec![],
                client_id: "test".into(),
                reconnect_policy: Default::default(),
            },
        ).await.unwrap();

        let profile = client.auth_guest(AuthRequestDto {
            device_id: "dev-1".into(),
            preferred_username: None,
            display_name: None,
        }).await.unwrap();

        assert_eq!(profile.id, "user-1");
        assert_eq!(profile.username, "alice");
    }

    #[tokio::test]
    async fn auth_stores_session_id() {
        let client = make_client(vec![auth_response("sess-abc", "user-2")]);
        client.transports.connect_with(
            TransportKind::InternetZenoh,
            ConnectOptions {
                locators: vec![],
                client_id: "t".into(),
                reconnect_policy: Default::default(),
            },
        ).await.unwrap();

        client.auth_guest(AuthRequestDto {
            device_id: "dev-2".into(), preferred_username: None, display_name: None,
        }).await.unwrap();

        let sid = client.session_id().await.unwrap();
        assert_eq!(sid, "sess-abc");
    }

    #[tokio::test]
    async fn request_without_connection_returns_not_connected() {
        let client = OnlineClient::new(TransportSelector::new(HashMap::new()));
        let result = client.auth_guest(AuthRequestDto {
            device_id: "x".into(), preferred_username: None, display_name: None,
        }).await;
        assert!(matches!(result, Err(OnlineClientError::NotConnected)));
    }

    #[tokio::test]
    async fn subscription_returns_empty_stream_from_mock() {
        let client = make_client(vec![]);
        client.transports.connect_with(
            TransportKind::InternetZenoh,
            ConnectOptions {
                locators: vec![],
                client_id: "t".into(),
                reconnect_policy: Default::default(),
            },
        ).await.unwrap();

        let stream = client.subscribe_room_events("room-1").await.unwrap();
        let items: Vec<_> = StreamExt::collect::<Vec<_>>(stream).await;
        assert!(items.is_empty());
    }

    #[test]
    fn online_game_command_dto_serializes() {
        let cmd = OnlineGameCommandDto::PlayCard {
            card_id: "KH".to_owned(),
            declared_suit: Some("Hearts".to_owned()),
        };
        let json = serde_json::to_string(&cmd).unwrap();
        // camelCase renaming: PlayCard → playCard
        assert!(json.contains("playCard"), "got: {json}");
        assert!(json.contains("KH"));
    }
}
