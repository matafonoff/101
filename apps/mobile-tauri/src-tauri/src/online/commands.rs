// Stage 12 — Tauri command bindings for the online client.
//
// Angular invokes these via `invoke(...)`. Events are emitted back via
// `app_handle.emit(...)` using the event names defined here.

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use futures::StreamExt;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::Notify;

use game101_transport::{
    ConnectOptions, GameTransport, ReconnectPolicy, TransportEvent, TransportKind,
    ZenohClientConfig, ZenohTransportAdapter,
};
use game101_transport::security::{RuntimeEnvironment, SecureTransportConfig, SecureTransportMode};
use game101_protocol::game101::envelope::ServerEnvelope;

use crate::online::client::{
    AuthRequestDto, CreateRoomDto, FriendListDto, JoinRoomDto, OnlineClient,
    OnlineClientError, OnlineGameCommandDto, ResumeSessionDto, RoomListItemDto,
    RoomSnapshotDto, SearchUsersDto, UserProfileDto,
};
use crate::online::game_tracker::{OnlineGameTracker, SeatInfo};

// ── Tauri event names ─────────────────────────────────────────────────────────

pub const EVT_TRANSPORT:       &str = "online-transport-event";
pub const EVT_ROOM_SNAPSHOT:   &str = "online-room-snapshot";
pub const EVT_GAME_EVENTS:     &str = "online-game-events";
pub const EVT_USER_NOTIF:      &str = "online-user-notification";
pub const EVT_ERROR:           &str = "online-error";

// ── Serialisable transport event payload (sent as Tauri events) ───────────────

#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum TransportEventDto {
    Connecting,
    Connected,
    Disconnected { error: Option<String> },
    Reconnecting { attempt: u32 },
    Reconnected,
    ConnectionFailed { error: String },
}

pub fn transport_event_to_dto(ev: &TransportEvent) -> Option<TransportEventDto> {
    match ev {
        TransportEvent::Connecting { .. } => Some(TransportEventDto::Connecting),
        TransportEvent::Connected { .. } => Some(TransportEventDto::Connected),
        TransportEvent::Disconnected { reason, .. } => {
            use game101_transport::DisconnectReason;
            let error = match reason {
                DisconnectReason::NetworkError(e) => Some(e.clone()),
                DisconnectReason::SessionExpired => Some("session expired".into()),
                DisconnectReason::ServerShutdown => Some("server shutdown".into()),
                DisconnectReason::Requested => None,
            };
            Some(TransportEventDto::Disconnected { error })
        }
        TransportEvent::Reconnecting { attempt, .. } => {
            Some(TransportEventDto::Reconnecting { attempt: *attempt })
        }
        TransportEvent::Reconnected { .. } => Some(TransportEventDto::Reconnected),
        TransportEvent::ConnectionFailed { error, .. } => {
            Some(TransportEventDto::ConnectionFailed { error: error.clone() })
        }
        TransportEvent::MessageDecodeFailed { .. } => None,
    }
}

// ── Shared online state managed by Tauri ─────────────────────────────────────

pub struct OnlineState {
    pub client: Arc<OnlineClient>,
    pub transport: Arc<dyn GameTransport>,
    /// Concrete adapter — used for enter_reconnect_if_idle() and events streaming.
    pub adapter: Arc<ZenohTransportAdapter>,
    /// true when OS reports at least one non-loopback interface with an address.
    pub network_gate: Arc<AtomicBool>,
    /// Notified by the network monitor when gate transitions false → true.
    pub network_notify: Arc<Notify>,
    /// Tracks online game state built from server-pushed GameEventBatch messages.
    pub game_tracker: Arc<tokio::sync::Mutex<OnlineGameTracker>>,
    /// The authenticated user ID (set after auth_guest succeeds).
    pub my_user_id: Arc<tokio::sync::RwLock<Option<String>>>,
}

impl OnlineState {
    pub fn new() -> Self {
        let network_gate = Arc::new(AtomicBool::new(true));
        let network_notify = Arc::new(Notify::new());

        // Build internet transport as the sole adapter.
        let zconfig = ZenohClientConfig {
            locators: vec![],
            client_id: "mobile-client".to_owned(),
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
        let adapter = Arc::new(ZenohTransportAdapter::new(
            zconfig,
            Arc::clone(&network_gate),
            Arc::clone(&network_notify),
        ));

        let mut map: HashMap<TransportKind, Arc<dyn game101_transport::GameTransport>> =
            HashMap::new();
        map.insert(
            TransportKind::InternetZenoh,
            Arc::clone(&adapter) as Arc<dyn game101_transport::GameTransport>,
        );

        let selector = game101_transport::TransportSelector::new(map);
        let transport: Arc<dyn GameTransport> = Arc::clone(&adapter) as Arc<dyn GameTransport>;
        Self {
            client: OnlineClient::new(selector),
            transport,
            adapter,
            network_gate,
            network_notify,
            game_tracker: Arc::new(tokio::sync::Mutex::new(OnlineGameTracker::new())),
            my_user_id: Arc::new(tokio::sync::RwLock::new(None)),
        }
    }
}

// ── Error helper ──────────────────────────────────────────────────────────────

fn cmd_err(e: OnlineClientError) -> String {
    e.to_string()
}

/// Turn a zenoh-pushed `ServerEnvelope` into a JSON room snapshot for the webview (protobuf stays in Rust).
/// Also initialises the game tracker when the snapshot status becomes InGame.
// #region agent log
fn dbg_log(msg: &str, data: serde_json::Value) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true)
        .open("/Users/stevex/src/@he3/101/.cursor/debug-c318cc.log")
    {
        let entry = serde_json::json!({
            "sessionId": "c318cc",
            "timestamp": std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis(),
            "location": "commands.rs",
            "message": msg,
            "data": data,
        });
        let _ = writeln!(f, "{}", entry);
    }
}
// #endregion

async fn emit_room_snapshot_push(
    handle: &AppHandle,
    envelope: ServerEnvelope,
    tracker: Arc<tokio::sync::Mutex<OnlineGameTracker>>,
    my_user_id: Arc<tokio::sync::RwLock<Option<String>>>,
) {
    match OnlineClient::room_snapshot_dto_from_server_envelope(envelope) {
        Ok(dto) => {
            // #region agent log
            if dto.status != "2" {
                let seats_ready: Vec<serde_json::Value> = dto.seats.iter().map(|s| serde_json::json!({
                    "userId": s.user_id.as_deref().unwrap_or("empty"),
                    "isReady": s.is_ready,
                })).collect();
                dbg_log("H2: room-push received at Tauri (non-InGame)", serde_json::json!({
                    "status": dto.status,
                    "revision": dto.revision,
                    "seats": seats_ready,
                    "hypothesisId": "H2",
                }));
            }
            // #endregion

            // When the room FIRST enters InGame, seed the tracker with the seat/player mapping.
            // Status "2" = InGame (RoomStatus::InGame wire value).
            // Guard: only init once — do NOT re-init on every subsequent InGame push (after
            // each game move) because that would reset hand_size→0 and overwrite my_player_id.
            if dto.status == "2" {
                let needs_init = tracker.lock().await.my_player_id.is_none();
                if needs_init {
                    let my_uid = my_user_id.read().await.clone().unwrap_or_default();
                    let seats: Vec<SeatInfo> = dto.seats.iter().map(|s| SeatInfo {
                        user_id: s.user_id.clone(),
                        player_uuid: s.player_uuid.clone().unwrap_or_default(),
                        display_name: s.display_name.clone(),
                        is_bot: s.is_bot,
                    }).collect();
                    // #region agent log
                    dbg_log("fix: init_from_seats guard (zenoh push)", serde_json::json!({
                        "my_uid": my_uid,
                        "seat_uuids": seats.iter().map(|s| s.player_uuid.as_str()).collect::<Vec<_>>(),
                    }));
                    // #endregion
                    // init_from_seats returns a view if game events arrived before this snapshot (race recovery).
                    let view = {
                        let mut t = tracker.lock().await;
                        t.init_from_seats(&my_uid, &seats)
                    };
                    if let Some(view_dto) = view {
                        let _ = handle.emit(EVT_GAME_EVENTS, view_dto);
                    }
                }
            } else {
                // Room left InGame → reset tracker so the next game can re-initialize.
                let mut t = tracker.lock().await;
                if t.my_player_id.is_some() {
                    *t = OnlineGameTracker::new();
                }
            }
            let _ = handle.emit(EVT_ROOM_SNAPSHOT, dto);
        }
        Err(_) => {
            // Room topic may carry non-snapshot envelopes; ignore quietly.
        }
    }
}

// ── Tauri commands ────────────────────────────────────────────────────────────

/// Connect to the server using Internet/zenoh transport.
#[tauri::command]
pub async fn connect_online(
    locators: Vec<String>,
    state: State<'_, OnlineState>,
) -> Result<(), String> {
    let options = ConnectOptions {
        locators,
        client_id: uuid::Uuid::new_v4().to_string(),
        reconnect_policy: ReconnectPolicy::default(),
    };
    state.client.connect(TransportKind::InternetZenoh, options).await.map_err(cmd_err)?;

    if let Err(e) = state.client.ping_server().await {
        let msg = cmd_err(e);
        // Don't call client.disconnect() — that would clear connect_options and
        // prevent the reconnect loop from running. Instead, enter the reconnect
        // loop directly so the adapter retries until the game server responds.
        state.adapter.enter_reconnect_if_idle();
        return Err(msg);
    }

    Ok(())
}

/// Authenticate as a guest using a device ID.
#[tauri::command]
pub async fn auth_guest(
    request: AuthRequestDto,
    app: AppHandle,
    state: State<'_, OnlineState>,
) -> Result<UserProfileDto, String> {
    let profile = state.client.auth_guest(request).await.map_err(cmd_err)?;

    // Store authenticated user ID for the game tracker.
    *state.my_user_id.write().await = Some(profile.id.clone());

    // Subscribe to user inbox after auth.
    let user_id = profile.id.clone();
    let client = state.client.clone();
    let handle = app.clone();
    let tracker = Arc::clone(&state.game_tracker);
    tokio::spawn(async move {
        if let Ok(mut stream) = client.subscribe_user_inbox(&user_id).await {
            while let Some(item) = stream.next().await {
                match item {
                    Ok(envelope) => {
                        use prost::Message as _;
                        let bytes = envelope.encode_to_vec();
                        // Try to process as game events first.
                        let view = {
                            let mut t = tracker.lock().await;
                            t.apply_bytes(&bytes)
                        };
                        // #region agent log
                        {
                            use std::io::Write as _;
                            let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
                            let line = serde_json::json!({"sessionId":"c318cc","hypothesisId":"C","location":"commands.rs:auth_guest:inbox","message":"user inbox event","data":{"bytes_len":bytes.len(),"view_emitted":view.is_some()},"timestamp":ts,"runId":"post-fix"});
                            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("/Users/stevex/src/@he3/101/.cursor/debug-c318cc.log") { let _ = writeln!(f, "{}", line); }
                        }
                        // #endregion
                        if let Some(view_dto) = view {
                            let _ = handle.emit(EVT_GAME_EVENTS, view_dto);
                        } else {
                            // Not game events — forward as raw user notification.
                            let _ = handle.emit(EVT_USER_NOTIF, bytes);
                        }
                    }
                    Err(e) => {
                        let _ = handle.emit(EVT_ERROR, e.to_string());
                        break;
                    }
                }
            }
        }
    });

    Ok(profile)
}

/// Create an online game room.
#[tauri::command]
pub async fn create_online_room(
    request: CreateRoomDto,
    app: AppHandle,
    state: State<'_, OnlineState>,
) -> Result<RoomSnapshotDto, String> {
    let snapshot = state.client.create_room(request).await.map_err(cmd_err)?;
    let room_id = snapshot.room_id.clone();
    let client = state.client.clone();
    let handle = app.clone();
    let tracker = Arc::clone(&state.game_tracker);
    let my_uid = Arc::clone(&state.my_user_id);
    tokio::spawn(async move {
        if let Ok(mut stream) = client.subscribe_room_events(&room_id).await {
            while let Some(item) = stream.next().await {
                match item {
                    Ok(envelope) => emit_room_snapshot_push(&handle, envelope, Arc::clone(&tracker), Arc::clone(&my_uid)).await,
                    Err(e) => {
                        let _ = handle.emit(EVT_ERROR, e.to_string());
                        break;
                    }
                }
            }
        }
    });
    Ok(snapshot)
}

/// List public rooms available to join.
#[tauri::command]
pub async fn list_public_rooms(
    state: State<'_, OnlineState>,
) -> Result<Vec<RoomListItemDto>, String> {
    state.client.list_public_rooms().await.map_err(cmd_err)
}

/// Join an existing room. Also subscribes to room events via zenoh pub/sub.
#[tauri::command]
pub async fn join_online_room(
    request: JoinRoomDto,
    app: AppHandle,
    state: State<'_, OnlineState>,
) -> Result<RoomSnapshotDto, String> {
    let room_id = request.room_id.clone();
    let snapshot = state.client.join_room(request).await.map_err(cmd_err)?;

    // Subscribe to room events.
    let client = state.client.clone();
    let handle = app.clone();
    let tracker = Arc::clone(&state.game_tracker);
    let my_uid = Arc::clone(&state.my_user_id);
    tokio::spawn(async move {
        if let Ok(mut stream) = client.subscribe_room_events(&room_id).await {
            while let Some(item) = stream.next().await {
                match item {
                    Ok(envelope) => emit_room_snapshot_push(&handle, envelope, Arc::clone(&tracker), Arc::clone(&my_uid)).await,
                    Err(e) => {
                        let _ = handle.emit(EVT_ERROR, e.to_string());
                        break;
                    }
                }
            }
        }
    });

    Ok(snapshot)
}

/// Leave the current room.
#[tauri::command]
pub async fn leave_online_room(state: State<'_, OnlineState>) -> Result<(), String> {
    state.client.leave_room().await.map_err(cmd_err)
}

/// Host: start the match when the room is waiting and at least two players are seated.
#[tauri::command]
pub async fn start_online_room_game(
    app: AppHandle,
    state: State<'_, OnlineState>,
) -> Result<RoomSnapshotDto, String> {
    let snapshot = state.client.start_room_game().await.map_err(cmd_err)?;
    // Immediately seed the tracker so it's ready before user-inbox GameEventBatch arrives.
    // This prevents the race where inbox events arrive before the zenoh room-push.
    if snapshot.status == "2" {
        let my_uid = state.my_user_id.read().await.clone().unwrap_or_default();
        let seats: Vec<SeatInfo> = snapshot.seats.iter().map(|s| SeatInfo {
            user_id: s.user_id.clone(),
            player_uuid: s.player_uuid.clone().unwrap_or_default(),
            display_name: s.display_name.clone(),
            is_bot: s.is_bot,
        }).collect();
        // #region agent log
        {
            use std::io::Write as _;
            let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
            let data = serde_json::json!({"my_uid": my_uid, "seats_count": seats.len(), "player_uuids": seats.iter().map(|s| s.player_uuid.as_str()).collect::<Vec<_>>()});
            let line = serde_json::json!({"sessionId":"c318cc","hypothesisId":"B","location":"commands.rs:start_online_room_game","message":"initing tracker from RPC response","data":data,"timestamp":ts,"runId":"post-fix"});
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("/Users/stevex/src/@he3/101/.cursor/debug-c318cc.log") { let _ = writeln!(f, "{}", line); }
        }
        // #endregion
        let view = state.game_tracker.lock().await.init_from_seats(&my_uid, &seats);
        if let Some(view_dto) = view {
            let _ = app.emit(EVT_GAME_EVENTS, view_dto);
        }
    }
    Ok(snapshot)
}

/// Confirm readiness during the ready-check phase.
#[tauri::command]
pub async fn set_ready_online(state: State<'_, OnlineState>) -> Result<RoomSnapshotDto, String> {
    state.client.set_ready().await.map_err(cmd_err)
}

/// Play a card.
#[tauri::command]
pub async fn online_play_card(
    card_id: String,
    declared_suit: Option<String>,
    state: State<'_, OnlineState>,
) -> Result<(), String> {
    state.client
        .submit_game_command(OnlineGameCommandDto::PlayCard { card_id, declared_suit })
        .await
        .map_err(cmd_err)
}

/// Draw a card.
#[tauri::command]
pub async fn online_draw_card(state: State<'_, OnlineState>) -> Result<(), String> {
    state.client
        .submit_game_command(OnlineGameCommandDto::DrawCard)
        .await
        .map_err(cmd_err)
}

/// End your turn.
#[tauri::command]
pub async fn online_end_turn(state: State<'_, OnlineState>) -> Result<(), String> {
    state.client
        .submit_game_command(OnlineGameCommandDto::EndTurn)
        .await
        .map_err(cmd_err)
}

/// Signal readiness to start the next round after a round has ended.
#[tauri::command]
pub async fn online_confirm_next_round(state: State<'_, OnlineState>) -> Result<(), String> {
    state.client
        .confirm_next_round()
        .await
        .map_err(cmd_err)
}

/// Search for users by query.
#[tauri::command]
pub async fn search_users(
    query: String,
    limit: Option<i32>,
    state: State<'_, OnlineState>,
) -> Result<Vec<UserProfileDto>, String> {
    state.client
        .search_users(SearchUsersDto { query, limit: limit.unwrap_or(10) as u32 })
        .await
        .map_err(cmd_err)
}

/// Send a friend request to a user.
#[tauri::command]
pub async fn send_friend_request(
    target_user_id: String,
    state: State<'_, OnlineState>,
) -> Result<FriendListDto, String> {
    state.client.send_friend_request(target_user_id).await.map_err(cmd_err)
}

/// Accept or reject a friend request.
#[tauri::command]
pub async fn respond_friend_request(
    requester_user_id: String,
    accept: bool,
    state: State<'_, OnlineState>,
) -> Result<FriendListDto, String> {
    state.client.respond_friend_request(requester_user_id, accept).await.map_err(cmd_err)
}

/// Get the current user's friend list.
#[tauri::command]
pub async fn get_friends(state: State<'_, OnlineState>) -> Result<FriendListDto, String> {
    state.client.get_friends().await.map_err(cmd_err)
}

/// Resume an existing session after reconnect.
#[tauri::command]
pub async fn resume_online_session(state: State<'_, OnlineState>) -> Result<ResumeSessionDto, String> {
    state.client.resume_session().await.map_err(cmd_err)
}
