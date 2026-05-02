// Stage 11 — Zenoh Gateway: request dispatch, session middleware, event publishing.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use prost::Message;
use tokio::sync::{broadcast, RwLock};
use tracing::{debug, error, info, warn};
use uuid::Uuid;

use game101_protocol::game101::envelope::{ClientEnvelope, HeartbeatResponse, ResumeSessionResponse, ServerEnvelope};
use game101_protocol::game101::error::{ErrorCode, ErrorResponse};
use game101_server_core::handlers::{
    handle_auth, handle_create_room, handle_get_friends, handle_join_room,
    handle_leave_room, handle_list_public_rooms, handle_respond_friend_request,
    handle_search_users, handle_send_friend_request,
};
use game101_server_core::projection::project_room_snapshot_for_user;
use game101_server_core::rate_limit::{InMemoryRateLimiter, RateLimitScope, RateLimiter};
use game101_server_core::room::{
    spawn_room_actor, Repositories, RoomActorHandle, RoomRuntimeState, RoomSnapshotData, BotService,
};
use game101_server_core::runtime::{RuntimeStateStore, SessionId};
use game101_server_core::services::{AuthService, FriendService, RoomService, UserService};
use game101_server_core::storage::{RoomId, UserId};
use game101_transport::{RPC_QUERYABLE, TransportTopic};

// ─────────────────────────────────────────────────────────────────────────────
// Application — service container
// ─────────────────────────────────────────────────────────────────────────────

/// Broadcast message type for room event publishing.
pub type RoomEventMsg = (RoomId, ServerEnvelope);
/// Broadcast message type for user inbox publishing.
pub type UserInboxMsg = (UserId, ServerEnvelope);

pub struct Application {
    pub auth: Arc<AuthService>,
    pub users: Arc<UserService>,
    pub friends: Arc<FriendService>,
    pub rooms: Arc<RoomService>,
    pub runtime: Arc<dyn RuntimeStateStore>,
    pub repositories: Arc<Repositories>,
    pub bot_service: Arc<BotService>,
    /// Channel for gateway to publish room events to zenoh.
    pub room_event_tx: broadcast::Sender<RoomEventMsg>,
    /// Channel for gateway to publish user notifications to zenoh.
    pub user_inbox_tx: broadcast::Sender<UserInboxMsg>,
    /// Active room actor handles keyed by room_id.
    pub room_actors: RwLock<HashMap<String, RoomActorHandle>>,
    /// Per-user, per-scope rate limiter.
    pub rate_limiter: Arc<dyn RateLimiter>,
}

impl Application {
    pub fn new(
        auth: Arc<AuthService>,
        users: Arc<UserService>,
        friends: Arc<FriendService>,
        rooms: Arc<RoomService>,
        runtime: Arc<dyn RuntimeStateStore>,
        repositories: Arc<Repositories>,
        bot_service: Arc<BotService>,
    ) -> Arc<Self> {
        let (room_event_tx, _) = broadcast::channel(256);
        let (user_inbox_tx, _) = broadcast::channel(256);
        Arc::new(Self {
            auth,
            users,
            friends,
            rooms,
            runtime,
            repositories,
            bot_service,
            room_event_tx,
            user_inbox_tx,
            room_actors: RwLock::new(HashMap::new()),
            rate_limiter: Arc::new(InMemoryRateLimiter::new()),
        })
    }

    /// Check rate limit for (user_key, scope). Returns an error envelope when
    /// the limit is exceeded and logs the event.
    pub async fn check_rate_limit(
        &self,
        request_id: &str,
        user_key: &str,
        scope: RateLimitScope,
    ) -> Result<(), ServerEnvelope> {
        if !self.rate_limiter.check(user_key, scope.clone()).await {
            warn!(user_key, ?scope, "rate limit exceeded");
            return Err(error_envelope(request_id, ErrorCode::RateLimited, "rate limit exceeded"));
        }
        Ok(())
    }

    /// Look up a session to get the authenticated user_id, or return an error envelope.
    pub async fn resolve_user(&self, session_id: &str) -> Result<UserId, ServerEnvelope> {
        if session_id.is_empty() {
            return Err(error_envelope("", ErrorCode::Unauthorized, "missing session_id"));
        }
        match self.runtime.load_session(SessionId(session_id.to_owned())).await {
            Ok(Some(session)) => Ok(session.user_id),
            Ok(None) => Err(error_envelope("", ErrorCode::Unauthorized, "session not found")),
            Err(e) => Err(error_envelope("", ErrorCode::Internal, &e.to_string())),
        }
    }

    /// Get or spawn a RoomActor for the given room.
    pub async fn get_or_spawn_actor(
        self: &Arc<Self>,
        room_id: &RoomId,
        node_id: &str,
    ) -> Option<RoomActorHandle> {
        {
            let actors = self.room_actors.read().await;
            if let Some(h) = actors.get(&room_id.0) {
                return Some(h.clone());
            }
        }
        // Try to load room and spawn actor.
        let room = self.repositories.rooms.get_room(room_id).await.ok()??;
        let owner_id = UserId(room.owner_user_id.clone());
        let state = if let Some(lobby) = self.rooms.lobby().get(room_id).await {
            lobby.to_runtime_state()
        } else {
            RoomRuntimeState {
                room_id: room_id.clone(),
                phase: game101_server_core::room::RoomPhase::Waiting,
                owner_id: owner_id.clone(),
                participants: vec![],
                spectators: std::collections::HashSet::new(),
                current_match_id: None,
                max_players: room.max_players as u8,
                allow_spectators: room.allow_spectators,
                ready_check_deadline_ms: None,
            }
        };
        match spawn_room_actor(
            node_id.to_owned(),
            state,
            self.runtime.clone(),
            self.repositories.clone(),
            Default::default(),
            self.bot_service.clone(),
            Some(self.room_event_tx.clone()),
            Some(self.user_inbox_tx.clone()),
        )
        .await
        {
            Ok(handle) => {
                self.room_actors.write().await.insert(room_id.0.clone(), handle.clone());
                Some(handle)
            }
            Err(e) => {
                warn!(room_id = %room_id.0, error = %e, "failed to spawn room actor");
                None
            }
        }
    }

    pub fn publish_room_event(&self, room_id: RoomId, envelope: ServerEnvelope) {
        let _ = self.room_event_tx.send((room_id, envelope));
    }

    pub fn publish_user_inbox(&self, user_id: UserId, envelope: ServerEnvelope) {
        let _ = self.user_inbox_tx.send((user_id, envelope));
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// ZenohGateway
// ─────────────────────────────────────────────────────────────────────────────

pub struct ZenohGateway {
    pub node_id: String,
    pub session: zenoh::Session,
    pub application: Arc<Application>,
}

impl ZenohGateway {
    pub fn new(node_id: String, session: zenoh::Session, application: Arc<Application>) -> Self {
        Self { node_id, session, application }
    }

    /// Start the gateway: register the RPC queryable and pub/sub forwarders (health is registered in `main`).
    pub async fn start(&self) -> anyhow::Result<()> {
        self.start_rpc_queryable().await?;
        self.start_room_event_forwarder().await;
        self.start_user_inbox_forwarder().await;
        Ok(())
    }

    /// Register the RPC queryable at [`RPC_QUERYABLE`] (stable; routing is infra).
    async fn start_rpc_queryable(&self) -> anyhow::Result<()> {
        let key = RPC_QUERYABLE.to_string();
        info!(%key, "registering RPC queryable");

        let queryable = self
            .session
            .declare_queryable(&key as &str)
            .await
            .map_err(|e| anyhow::anyhow!("zenoh queryable error: {e}"))?;

        let app = self.application.clone();
        let node_id = self.node_id.clone();

        tokio::spawn(async move {
            loop {
                match queryable.recv_async().await {
                    Ok(query) => {
                        let payload_bytes = query
                            .payload()
                            .map(|p| p.to_bytes().into_owned())
                            .unwrap_or_default();

                        let response = handle_rpc_request(&app, &node_id, &payload_bytes).await;
                        let response_bytes = response.encode_to_vec();

                        if let Err(e) = query.reply(key.clone(), response_bytes).await {
                            warn!(error = %e, "failed to send RPC reply");
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        Ok(())
    }

    /// Forward room events from the application channel to zenoh pub/sub.
    async fn start_room_event_forwarder(&self) {
        let mut rx = self.application.room_event_tx.subscribe();
        let session = self.session.clone();

        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok((room_id, envelope)) => {
                        let key = TransportTopic::RoomEvents { room_id: room_id.0.clone() }.key_expr();
                        let bytes = envelope.encode_to_vec();
                        if let Err(e) = session.put(&key as &str, bytes).await {
                            warn!(room_id = %room_id.0, error = %e, "room event publish failed");
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        warn!(skipped = n, "room event forwarder lagged");
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }

    /// Forward user inbox messages from the application channel to zenoh pub/sub.
    async fn start_user_inbox_forwarder(&self) {
        let mut rx = self.application.user_inbox_tx.subscribe();
        let session = self.session.clone();

        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok((user_id, envelope)) => {
                        let key = TransportTopic::UserInbox { user_id: user_id.0.clone() }.key_expr();
                        let bytes = envelope.encode_to_vec();
                        if let Err(e) = session.put(&key as &str, bytes).await {
                            warn!(user_id = %user_id.0, error = %e, "user inbox publish failed");
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        warn!(skipped = n, "user inbox forwarder lagged");
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// RPC request handler
// ─────────────────────────────────────────────────────────────────────────────

/// Decode a `ClientEnvelope`, dispatch to the appropriate service, return a `ServerEnvelope`.
pub async fn handle_rpc_request(
    app: &Arc<Application>,
    node_id: &str,
    bytes: &[u8],
) -> ServerEnvelope {
    // Decode.
    let envelope = match ClientEnvelope::decode(bytes) {
        Ok(e) => e,
        Err(e) => {
            error!(error = %e, "failed to decode ClientEnvelope");
            return error_envelope("", ErrorCode::Unspecified, "decode error");
        }
    };

    let request_id = envelope.request_id.clone();

    // Validate request_id.
    if request_id.is_empty() {
        return error_envelope("", ErrorCode::Unspecified, "request_id must not be empty");
    }

    debug!(%request_id, "handling RPC request");

    // Dispatch.
    match dispatch(app, node_id, envelope).await {
        Ok(payload) => payload,
        Err(err_env) => err_env,
    }
}

async fn dispatch(
    app: &Arc<Application>,
    node_id: &str,
    env: ClientEnvelope,
) -> Result<ServerEnvelope, ServerEnvelope> {
    use game101_protocol::game101::envelope::client_envelope::Payload;

    let request_id = env.request_id.clone();
    let session_id = env.session_id.clone();
    let now_ms = now_ms();

    let payload = env.payload.ok_or_else(|| {
        error_envelope(&request_id, ErrorCode::Unspecified, "missing payload")
    })?;

    match payload {
        // ── Auth (no session required) ────────────────────────────────────────
        Payload::Auth(req) => {
            // Rate limit by client node_id (proxy for IP in this architecture).
            app.check_rate_limit(&request_id, node_id, RateLimitScope::Auth).await?;
            use game101_server_core::handlers::AuthResult;
            match handle_auth(&app.auth, req).await {
                // Outer envelope `session_id` must be the new session: clients (e.g. Tauri) persist
                // `ServerEnvelope.session_id` after auth; the inbound envelope has no session yet.
                AuthResult::Ok(resp) => {
                    let new_sid = resp.session_id.clone();
                    Ok(ok_envelope(
                        &request_id,
                        &new_sid,
                        now_ms,
                        game101_protocol::game101::envelope::server_envelope::Payload::Auth(resp),
                    ))
                }
                AuthResult::Err(err) => {
                    warn!(%request_id, "auth failed");
                    Ok(error_envelope_with_id(&request_id, err))
                }
            }
        }

        // ── Heartbeat (no session required) ───────────────────────────────────
        Payload::Heartbeat(_req) => {
            Ok(ok_envelope(&request_id, &session_id, now_ms,
                game101_protocol::game101::envelope::server_envelope::Payload::Heartbeat(
                    HeartbeatResponse { server_time_ms: now_ms },
                )))
        }

        // ── Resume session ────────────────────────────────────────────────────
        Payload::ResumeSession(req) => {
            // Rate limit by node_id — prevents reconnect storms.
            app.check_rate_limit(&request_id, node_id, RateLimitScope::ReconnectResume).await?;
            let prev_id = req.previous_session_id.clone();
            let resumed = app.runtime.load_session(SessionId(prev_id.clone())).await
                .map(|s| s.is_some())
                .unwrap_or(false);
            if !resumed {
                debug!(%request_id, "resume session: session not found, issuing new");
            }
            let new_session_id = if resumed { prev_id.clone() } else { session_id.clone() };
            Ok(ok_envelope(&request_id, &new_session_id.clone(), now_ms,
                game101_protocol::game101::envelope::server_envelope::Payload::ResumeSession(
                    ResumeSessionResponse { session_id: new_session_id, resumed },
                )))
        }

        // ── Search users ──────────────────────────────────────────────────────
        Payload::SearchUsers(req) => {
            let user_id = authn(app, &request_id, &session_id).await?;
            app.check_rate_limit(&request_id, &user_id.0, RateLimitScope::UserSearch).await?;
            use game101_server_core::handlers::SearchResult;
            match handle_search_users(&app.users, req).await {
                SearchResult::Ok(resp) => Ok(ok_envelope(&request_id, &session_id, now_ms,
                    game101_protocol::game101::envelope::server_envelope::Payload::SearchUsers(resp))),
                SearchResult::Err(err) => Ok(error_envelope_with_id(&request_id, err)),
            }
        }

        // ── Friends ───────────────────────────────────────────────────────────
        Payload::SendFriendRequest(req) => {
            use game101_server_core::handlers::FriendResult;
            let user_id = authn(app, &request_id, &session_id).await?;
            app.check_rate_limit(&request_id, &user_id.0, RateLimitScope::FriendRequest).await?;
            match handle_send_friend_request(&app.friends, &user_id, req).await {
                FriendResult::Ok(resp) => Ok(ok_envelope(&request_id, &session_id, now_ms,
                    game101_protocol::game101::envelope::server_envelope::Payload::FriendList(resp))),
                FriendResult::Err(err) => Ok(error_envelope_with_id(&request_id, err)),
            }
        }

        Payload::RespondFriendRequest(req) => {
            use game101_server_core::handlers::FriendResult;
            let user_id = authn(app, &request_id, &session_id).await?;
            match handle_respond_friend_request(&app.friends, &user_id, req).await {
                FriendResult::Ok(resp) => Ok(ok_envelope(&request_id, &session_id, now_ms,
                    game101_protocol::game101::envelope::server_envelope::Payload::FriendList(resp))),
                FriendResult::Err(err) => Ok(error_envelope_with_id(&request_id, err)),
            }
        }

        Payload::GetFriends(req) => {
            use game101_server_core::handlers::FriendResult;
            let user_id = authn(app, &request_id, &session_id).await?;
            match handle_get_friends(&app.friends, &user_id, req).await {
                FriendResult::Ok(resp) => Ok(ok_envelope(&request_id, &session_id, now_ms,
                    game101_protocol::game101::envelope::server_envelope::Payload::FriendList(resp))),
                FriendResult::Err(err) => Ok(error_envelope_with_id(&request_id, err)),
            }
        }

        // ── Room ──────────────────────────────────────────────────────────────
        Payload::CreateRoom(req) => {
            use game101_server_core::handlers::RoomResult;
            let user_id = authn(app, &request_id, &session_id).await?;
            app.check_rate_limit(&request_id, &user_id.0, RateLimitScope::RoomCreation).await?;
            let display_name = resolve_display_name(app, &user_id).await;
            match handle_create_room(&app.rooms, &user_id, display_name, req).await {
                RoomResult::Ok(resp) => Ok(ok_envelope(&request_id, &session_id, now_ms,
                    game101_protocol::game101::envelope::server_envelope::Payload::RoomSnapshot(
                        resp.snapshot.unwrap_or_default(),
                    ))),
                RoomResult::Err(err) => Ok(error_envelope_with_id(&request_id, err)),
            }
        }

        Payload::ListPublicRooms(req) => {
            use game101_server_core::handlers::RoomResult;
            match handle_list_public_rooms(&app.rooms, req).await {
                RoomResult::Ok(resp) => Ok(ok_envelope(&request_id, &session_id, now_ms,
                    game101_protocol::game101::envelope::server_envelope::Payload::ListPublicRooms(resp))),
                RoomResult::Err(err) => Ok(error_envelope_with_id(&request_id, err)),
            }
        }

        Payload::JoinRoom(req) => {
            use game101_protocol::game101::envelope::server_envelope::Payload as SPayload;
            use game101_server_core::handlers::RoomResult;
            let user_id = authn(app, &request_id, &session_id).await?;
            let display_name = resolve_display_name(app, &user_id).await;
            match handle_join_room(&app.rooms, user_id, display_name, req).await {
                RoomResult::Ok(snap) => {
                    // Lobby join does not go through the room actor — still broadcast so
                    // zenoh subscribers (e.g. the host) receive an updated seat list.
                    if let Some(rid) = snap.room_id.clone() {
                        let pub_env = ok_envelope(
                            &Uuid::new_v4().to_string(),
                            "",
                            now_ms,
                            SPayload::RoomSnapshot(snap.clone()),
                        );
                        app.publish_room_event(RoomId(rid.value), pub_env);
                    }
                    Ok(ok_envelope(
                        &request_id,
                        &session_id,
                        now_ms,
                        SPayload::RoomSnapshot(snap),
                    ))
                }
                RoomResult::Err(err) => Ok(error_envelope_with_id(&request_id, err)),
            }
        }

        Payload::LeaveRoom(req) => {
            use game101_server_core::handlers::RoomResult;
            let user_id = authn(app, &request_id, &session_id).await?;
            match handle_leave_room(&app.rooms, &user_id, req).await {
                RoomResult::Ok(_) => Ok(ok_envelope_empty(&request_id, &session_id, now_ms)),
                RoomResult::Err(err) => Ok(error_envelope_with_id(&request_id, err)),
            }
        }

        Payload::SubscribeRoom(_req) => {
            let _user_id = authn(app, &request_id, &session_id).await?;
            // Subscription acknowledgement. The client subscribes to
            // `game101/v1/room/{room_id}/events` on the zenoh layer to receive pushes.
            Ok(ok_envelope_empty(&request_id, &session_id, now_ms))
        }

        Payload::StartRoomGame(req) => {
            use game101_protocol::game101::envelope::server_envelope::Payload as SPayload;
            use game101_server_core::room::RoomError;

            let user_id = authn(app, &request_id, &session_id).await?;
            app.check_rate_limit(&request_id, &user_id.0, RateLimitScope::GameStart).await?;

            let room_id = match req.room_id.as_ref() {
                None => {
                    return Ok(error_envelope(
                        &request_id,
                        ErrorCode::Unspecified,
                        "missing room_id",
                    ));
                }
                Some(rid) => RoomId(rid.value.clone()),
            };

            let Some(handle) = app.get_or_spawn_actor(&room_id, node_id).await else {
                return Ok(error_envelope(&request_id, ErrorCode::NotFound, "room not found"));
            };

            match handle.start_game(user_id.clone()).await {
                Ok(_) => {
                    let snap_blob = match app.runtime.load_room_snapshot(room_id.clone()).await {
                        Ok(Some(b)) => b,
                        Ok(None) | Err(_) => {
                            return Ok(error_envelope(
                                &request_id,
                                ErrorCode::Internal,
                                "failed to load room snapshot after start",
                            ));
                        }
                    };
                    let data = match RoomSnapshotData::from_blob(&snap_blob) {
                        Ok(d) => d,
                        Err(e) => {
                            return Ok(error_envelope(
                                &request_id,
                                ErrorCode::Internal,
                                &e.to_string(),
                            ));
                        }
                    };
                    let proto_snap = project_room_snapshot_for_user(
                        &data.room_state,
                        data.game_state.as_ref(),
                        &user_id,
                        data.revision,
                    );
                    Ok(ok_envelope(
                        &request_id,
                        &session_id,
                        now_ms,
                        SPayload::RoomSnapshot(proto_snap),
                    ))
                }
                Err(e) => {
                    let code = match &e {
                        RoomError::NotYourTurn | RoomError::InvalidGameCommand => {
                            ErrorCode::InvalidCommand
                        }
                        RoomError::WrongPhase => ErrorCode::InvalidPhase,
                        RoomError::SpectatorCannotPlay | RoomError::NotOwner => ErrorCode::Forbidden,
                        RoomError::NotMember | RoomError::NotFound(_) => ErrorCode::NotFound,
                        _ => ErrorCode::Internal,
                    };
                    Ok(error_envelope(&request_id, code, &e.to_string()))
                }
            }
        }

        Payload::SetReady(req) => {
            use game101_protocol::game101::envelope::server_envelope::Payload as SPayload;
            use game101_server_core::room::RoomError;

            let user_id = authn(app, &request_id, &session_id).await?;
            app.check_rate_limit(&request_id, &user_id.0, RateLimitScope::SetReady).await?;

            let room_id = match req.room_id.as_ref() {
                None => {
                    return Ok(error_envelope(
                        &request_id,
                        ErrorCode::Unspecified,
                        "missing room_id",
                    ));
                }
                Some(rid) => RoomId(rid.value.clone()),
            };

            let Some(handle) = app.get_or_spawn_actor(&room_id, node_id).await else {
                return Ok(error_envelope(&request_id, ErrorCode::NotFound, "room not found"));
            };

            match handle.set_ready(user_id.clone()).await {
                Ok(_) => {
                    let snap_blob = match app.runtime.load_room_snapshot(room_id.clone()).await {
                        Ok(Some(b)) => b,
                        Ok(None) | Err(_) => {
                            return Ok(error_envelope(
                                &request_id,
                                ErrorCode::Internal,
                                "failed to load room snapshot after set_ready",
                            ));
                        }
                    };
                    let data = match RoomSnapshotData::from_blob(&snap_blob) {
                        Ok(d) => d,
                        Err(e) => {
                            return Ok(error_envelope(
                                &request_id,
                                ErrorCode::Internal,
                                &e.to_string(),
                            ));
                        }
                    };
                    let proto_snap = project_room_snapshot_for_user(
                        &data.room_state,
                        data.game_state.as_ref(),
                        &user_id,
                        data.revision,
                    );
                    Ok(ok_envelope(
                        &request_id,
                        &session_id,
                        now_ms,
                        SPayload::RoomSnapshot(proto_snap),
                    ))
                }
                Err(e) => {
                    let code = match &e {
                        RoomError::WrongPhase => ErrorCode::InvalidPhase,
                        RoomError::NotMember | RoomError::NotFound(_) => ErrorCode::NotFound,
                        _ => ErrorCode::Internal,
                    };
                    Ok(error_envelope(&request_id, code, &e.to_string()))
                }
            }
        }

        // ── Confirm next round ────────────────────────────────────────────────
        Payload::ConfirmNextRound(req) => {
            use game101_server_core::room::RoomError;

            let user_id = authn(app, &request_id, &session_id).await?;

            let room_id = match req.room_id.as_ref() {
                None => return Ok(error_envelope(&request_id, ErrorCode::Unspecified, "missing room_id")),
                Some(rid) => RoomId(rid.value.clone()),
            };

            let Some(handle) = app.get_or_spawn_actor(&room_id, node_id).await else {
                return Ok(error_envelope(&request_id, ErrorCode::NotFound, "room not found"));
            };

            match handle.confirm_next_round(user_id).await {
                Ok(()) => Ok(ok_envelope_empty(&request_id, &session_id, now_ms)),
                Err(e) => {
                    let code = match &e {
                        RoomError::WrongPhase => ErrorCode::InvalidPhase,
                        RoomError::NotMember | RoomError::NotFound(_) => ErrorCode::NotFound,
                        _ => ErrorCode::Internal,
                    };
                    Ok(error_envelope(&request_id, code, &e.to_string()))
                }
            }
        }

        // ── Game commands ─────────────────────────────────────────────────────
        Payload::GameCommand(req) => {
            let user_id = authn(app, &request_id, &session_id).await?;
            app.check_rate_limit(&request_id, &user_id.0, RateLimitScope::GameCommand).await?;

            let game_id = req.game_id.as_ref().map(|g| g.value.clone()).unwrap_or_default();
            let expected_revision = req.expected_revision;
            // game_id maps to room_id in current architecture (one game per room).
            let room_id = RoomId(game_id.clone());

            // ── Pre-flight: load room snapshot to validate before hitting the actor ──
            let snapshot_data = app.runtime
                .load_room_snapshot(room_id.clone())
                .await
                .ok()
                .flatten()
                .and_then(|blob| game101_server_core::room::RoomSnapshotData::from_blob(&blob).ok());

            // Revision check: if the client specified expected_revision > 0, verify.
            if expected_revision > 0 {
                if let Some(ref snap) = snapshot_data {
                    if snap.revision != expected_revision {
                        warn!(
                            user = %user_id.0,
                            room = %room_id.0,
                            expected = expected_revision,
                            current = snap.revision,
                            "game command rejected: revision conflict"
                        );
                        return Ok(error_envelope(
                            &request_id,
                            ErrorCode::Conflict,
                            &format!("revision mismatch: expected {expected_revision}, current {}", snap.revision),
                        ));
                    }
                }
            }

            // Spectator pre-flight using cached snapshot.
            if let Some(ref snap) = snapshot_data {
                if snap.room_state.is_spectator(&user_id) {
                    warn!(user = %user_id.0, room = %room_id.0, "spectator attempted game command");
                    return Ok(error_envelope(
                        &request_id,
                        ErrorCode::Forbidden,
                        "spectators cannot submit game commands",
                    ));
                }
            }

            if let Some(handle) = app.get_or_spawn_actor(&room_id, node_id).await {
                match handle.submit_game_command(user_id.clone(), req).await {
                    Ok(updated_state) => {
                        // Build per-owner snapshot (no sensitive game state included).
                        let revision = snapshot_data.as_ref().map(|s| s.revision.saturating_add(1)).unwrap_or(1);
                        let snapshot = project_room_snapshot_for_user(
                            &updated_state, None, &updated_state.owner_id, revision,
                        );
                        let pub_env = ok_envelope(
                            &Uuid::new_v4().to_string(),
                            "",
                            now_ms,
                            game101_protocol::game101::envelope::server_envelope::Payload::RoomSnapshot(snapshot),
                        );
                        app.publish_room_event(room_id, pub_env);
                        Ok(ok_envelope_empty(&request_id, &session_id, now_ms))
                    }
                    Err(e) => {
                        use game101_server_core::room::RoomError;
                        let code = match &e {
                            RoomError::NotYourTurn => ErrorCode::InvalidCommand,
                            RoomError::WrongPhase => ErrorCode::InvalidPhase,
                            RoomError::SpectatorCannotPlay | RoomError::NotOwner => ErrorCode::Forbidden,
                            RoomError::NotMember | RoomError::NotFound(_) => ErrorCode::NotFound,
                            RoomError::InvalidGameCommand => ErrorCode::InvalidCommand,
                            _ => ErrorCode::Internal,
                        };
                        warn!(
                            user = %user_id.0,
                            room = %room_id.0,
                            error = %e,
                            "invalid game command"
                        );
                        Ok(error_envelope(&request_id, code, &e.to_string()))
                    }
                }
            } else {
                Ok(error_envelope(&request_id, ErrorCode::NotFound, "room not found or not started"))
            }
        }

        // ── Device key registration (pass-through stubs) ──────────────────────
        Payload::RegisterDeviceKey(_) | Payload::RotateDeviceKey(_) | Payload::RevokeDeviceKey(_) => {
            Ok(error_envelope(&request_id, ErrorCode::Unspecified, "device key RPC not implemented in this stage"))
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Helpers
// ─────────────────────────────────────────────────────────────────────────────

/// Session authentication helper: look up user_id or return an Err(ServerEnvelope).
/// Look up the authenticated user's display_name from the user repository.
/// Falls back to the raw user_id string if the profile cannot be fetched.
async fn resolve_display_name(app: &Arc<Application>, user_id: &UserId) -> String {
    match app.users.get_by_id(user_id).await {
        Ok(Some(rec)) => rec.display_name,
        _ => user_id.0.clone(),
    }
}

async fn authn(
    app: &Arc<Application>,
    request_id: &str,
    session_id: &str,
) -> Result<UserId, ServerEnvelope> {
    app.resolve_user(session_id).await.map_err(|mut e| {
        // Preserve original request_id in error envelope.
        if let Some(p) = e.payload.as_mut() {
            if let game101_protocol::game101::envelope::server_envelope::Payload::Error(err) = p {
                let _ = err; // already set
            }
        }
        e.request_id = request_id.to_owned();
        e
    })
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_millis() as i64
}

fn ok_envelope(
    request_id: &str,
    session_id: &str,
    server_time_ms: i64,
    payload: game101_protocol::game101::envelope::server_envelope::Payload,
) -> ServerEnvelope {
    ServerEnvelope {
        request_id: request_id.to_owned(),
        session_id: session_id.to_owned(),
        sequence: 0,
        server_time_ms,
        key_id: String::new(),
        payload: Some(payload),
    }
}

fn ok_envelope_empty(request_id: &str, session_id: &str, server_time_ms: i64) -> ServerEnvelope {
    ServerEnvelope {
        request_id: request_id.to_owned(),
        session_id: session_id.to_owned(),
        sequence: 0,
        server_time_ms,
        key_id: String::new(),
        payload: None,
    }
}

fn error_envelope(request_id: &str, code: ErrorCode, message: &str) -> ServerEnvelope {
    ServerEnvelope {
        request_id: request_id.to_owned(),
        session_id: String::new(),
        sequence: 0,
        server_time_ms: now_ms(),
        key_id: String::new(),
        payload: Some(game101_protocol::game101::envelope::server_envelope::Payload::Error(
            ErrorResponse {
                code: code as i32,
                message: message.to_owned(),
                retryable: matches!(code, ErrorCode::Internal),
            },
        )),
    }
}

fn error_envelope_with_id(request_id: &str, err: ErrorResponse) -> ServerEnvelope {
    ServerEnvelope {
        request_id: request_id.to_owned(),
        session_id: String::new(),
        sequence: 0,
        server_time_ms: now_ms(),
        key_id: String::new(),
        payload: Some(game101_protocol::game101::envelope::server_envelope::Payload::Error(err)),
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use game101_protocol::game101::envelope::client_envelope::Payload as CPayload;
    use game101_server_core::services::AuthService;
    use game101_server_core::storage::{UserId, RoomId};
    use game101_transport::TransportTopic;
    use std::sync::{Arc, Mutex};

    // ── Minimal mock infra ────────────────────────────────────────────────────

    use game101_redis::InMemoryRuntimeStateStore;
    use game101_server_core::runtime::{RuntimeStateStore, RuntimeSession};
    use game101_server_core::services::{FriendService, RoomService, UserService};

    fn make_app() -> Arc<Application> {
        let rt: Arc<dyn RuntimeStateStore> = Arc::new(InMemoryRuntimeStateStore::new());
        let users = make_mock_users();
        let friends = Arc::new(FriendService::new(
            Arc::new(MockFriendRepo),
            users.clone(),
        ));
        let rooms_repo: Arc<dyn game101_server_core::storage::RoomRepository> =
            Arc::new(MockRoomRepo::default());
        let room_service = Arc::new(RoomService::new(rooms_repo.clone()));
        let matches_repo: Arc<dyn game101_server_core::storage::MatchRepository> =
            Arc::new(MockMatchRepo);
        let repos = Arc::new(Repositories {
            rooms: rooms_repo.clone(),
            matches: matches_repo,
            users: users.clone(),
        });
        let auth = Arc::new(AuthService::new(users.clone(), rt.clone()));
        let user_svc = Arc::new(UserService::new(users.clone()));
        Application::new(auth, user_svc, friends, room_service, rt, repos, BotService::new())
    }

    fn make_mock_users() -> Arc<dyn game101_server_core::storage::UserRepository> {
        Arc::new(MockUserRepo::default())
    }

    // Mock UserRepository.
    #[derive(Default)]
    struct MockUserRepo {
        users: Mutex<HashMap<String, game101_server_core::storage::UserRecord>>,
        identities: Mutex<HashMap<(String, String), String>>,
    }

    #[async_trait::async_trait]
    impl game101_server_core::storage::UserRepository for MockUserRepo {
        async fn create_guest_user(&self, input: game101_server_core::storage::NewGuestUser)
            -> Result<game101_server_core::storage::UserRecord, game101_server_core::storage::RepositoryError>
        {
            let rec = game101_server_core::storage::UserRecord {
                id: input.id.clone(),
                username: input.username.clone(),
                display_name: input.display_name.clone(),
                avatar_item_id: None,
                timezone: "UTC".into(),
                is_bot: false,
                country_code: None, region_code: None, city_code: None,
                activity_area_id: None, locale: None,
            };
            self.users.lock().unwrap().insert(input.id.clone(), rec.clone());
            self.identities.lock().unwrap().insert(
                ("guest_device".into(), input.device_id.clone()), input.id.clone()
            );
            Ok(rec)
        }
        async fn create_bot_user(&self, _: game101_server_core::storage::NewBotUser)
            -> Result<game101_server_core::storage::UserRecord, game101_server_core::storage::RepositoryError>
        { Err(game101_server_core::storage::RepositoryError::Internal("stub".into())) }

        async fn get_by_id(&self, uid: &UserId)
            -> Result<Option<game101_server_core::storage::UserRecord>, game101_server_core::storage::RepositoryError>
        { Ok(self.users.lock().unwrap().get(&uid.0).cloned()) }

        async fn get_by_auth_identity(&self, provider: &str, subject: &str)
            -> Result<Option<game101_server_core::storage::UserRecord>, game101_server_core::storage::RepositoryError>
        {
            let key = (provider.to_owned(), subject.to_owned());
            let uid = self.identities.lock().unwrap().get(&key).cloned();
            if let Some(id) = uid {
                return self.get_by_id(&UserId(id)).await;
            }
            Ok(None)
        }
        async fn search(&self, _: &str, _: i64)
            -> Result<Vec<game101_server_core::storage::UserRecord>, game101_server_core::storage::RepositoryError>
        { Ok(vec![]) }
        async fn update_profile(&self, _: &UserId, _: game101_server_core::storage::UpdateProfile)
            -> Result<game101_server_core::storage::UserRecord, game101_server_core::storage::RepositoryError>
        { Err(game101_server_core::storage::RepositoryError::Internal("stub".into())) }
        async fn touch_last_login(&self, _: &UserId)
            -> Result<(), game101_server_core::storage::RepositoryError>
        { Ok(()) }
    }

    // Mock FriendRepository.
    struct MockFriendRepo;

    #[async_trait::async_trait]
    impl game101_server_core::storage::FriendRepository for MockFriendRepo {
        async fn send_request(&self, _: &UserId, _: &UserId)
            -> Result<game101_server_core::storage::FriendshipRecord, game101_server_core::storage::RepositoryError>
        { Err(game101_server_core::storage::RepositoryError::Internal("stub".into())) }
        async fn respond_request(&self, _: &str, _: game101_server_core::storage::FriendshipStatus)
            -> Result<game101_server_core::storage::FriendshipRecord, game101_server_core::storage::RepositoryError>
        { Err(game101_server_core::storage::RepositoryError::Internal("stub".into())) }
        async fn list_friends(&self, _: &UserId)
            -> Result<Vec<game101_server_core::storage::UserRecord>, game101_server_core::storage::RepositoryError>
        { Ok(vec![]) }
        async fn list_incoming_requests(&self, _: &UserId)
            -> Result<Vec<game101_server_core::storage::FriendshipRecord>, game101_server_core::storage::RepositoryError>
        { Ok(vec![]) }
        async fn list_outgoing_requests(&self, _: &UserId)
            -> Result<Vec<game101_server_core::storage::FriendshipRecord>, game101_server_core::storage::RepositoryError>
        { Ok(vec![]) }
        async fn find_request_between(&self, _: &UserId, _: &UserId)
            -> Result<Option<game101_server_core::storage::FriendshipRecord>, game101_server_core::storage::RepositoryError>
        { Ok(None) }
    }

    // Mock RoomRepository.
    #[derive(Default)]
    struct MockRoomRepo;

    #[async_trait::async_trait]
    impl game101_server_core::storage::RoomRepository for MockRoomRepo {
        async fn create_room(&self, input: game101_server_core::storage::NewRoom)
            -> Result<game101_server_core::storage::RoomRecord, game101_server_core::storage::RepositoryError>
        {
            Ok(game101_server_core::storage::RoomRecord {
                id: input.id, owner_user_id: input.owner_user_id, title: input.title,
                visibility: input.visibility, max_players: input.max_players,
                has_password: false, status: game101_server_core::storage::RoomStatus::Waiting,
                allow_spectators: true, allow_mid_game_join: true,
                activity_area_id: None, country_code: None, region_code: None,
                city_code: None, timezone: None,
            })
        }
        async fn get_room(&self, _: &RoomId)
            -> Result<Option<game101_server_core::storage::RoomRecord>, game101_server_core::storage::RepositoryError>
        { Ok(None) }
        async fn list_public_rooms(&self, _: i64, _: i64)
            -> Result<Vec<game101_server_core::storage::RoomRecord>, game101_server_core::storage::RepositoryError>
        { Ok(vec![]) }
        async fn update_room_status(&self, _: &RoomId, _: game101_server_core::storage::RoomStatus)
            -> Result<(), game101_server_core::storage::RepositoryError>
        { Ok(()) }
        async fn create_invite(&self, _: &RoomId, _: &str)
            -> Result<game101_server_core::storage::RoomInviteRecord, game101_server_core::storage::RepositoryError>
        { Ok(game101_server_core::storage::RoomInviteRecord { id: "i".into(), room_id: "r".into(), token_hash: "t".into() }) }
        async fn find_invite_by_hash(&self, _: &str)
            -> Result<Option<game101_server_core::storage::RoomInviteRecord>, game101_server_core::storage::RepositoryError>
        { Ok(None) }
    }

    struct MockMatchRepo;
    #[async_trait::async_trait]
    impl game101_server_core::storage::MatchRepository for MockMatchRepo {
        async fn create_match(&self, _: game101_server_core::storage::NewMatch)
            -> Result<game101_server_core::storage::MatchRecord, game101_server_core::storage::RepositoryError>
        { Err(game101_server_core::storage::RepositoryError::Internal("stub".into())) }
        async fn finish_match(&self, _: &game101_server_core::storage::MatchId)
            -> Result<(), game101_server_core::storage::RepositoryError>
        { Ok(()) }
        async fn save_match_players(&self, _: &game101_server_core::storage::MatchId, _: Vec<game101_server_core::storage::MatchPlayerResult>)
            -> Result<(), game101_server_core::storage::RepositoryError>
        { Ok(()) }
    }

    fn make_auth_envelope(device_id: &str) -> ClientEnvelope {
        use game101_protocol::game101::user::AuthRequest;
        ClientEnvelope {
            request_id: Uuid::new_v4().to_string(),
            session_id: String::new(),
            sequence: 1,
            client_time_ms: 0,
            key_id: String::new(),
            payload: Some(CPayload::Auth(AuthRequest {
                device_id: device_id.to_owned(),
                preferred_username: None,
                display_name: None,
            })),
        }
    }

    // ── Tests ─────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn decode_dispatch_auth_returns_session() {
        let app = make_app();
        let env = make_auth_envelope("device-1");
        let bytes = env.encode_to_vec();

        let resp = handle_rpc_request(&app, "node-1", &bytes).await;
        // Should return an AuthResponse, not an error.
        let payload = resp.payload.unwrap();
        assert!(
            matches!(payload, game101_protocol::game101::envelope::server_envelope::Payload::Auth(_)),
            "expected Auth response, got: {payload:?}"
        );
        assert!(
            !resp.session_id.is_empty(),
            "outer ServerEnvelope.session_id must be set for clients that only read the envelope"
        );
        if let game101_protocol::game101::envelope::server_envelope::Payload::Auth(a) = payload {
            assert_eq!(resp.session_id, a.session_id);
        }
    }

    #[tokio::test]
    async fn request_id_preserved_in_response() {
        let app = make_app();
        let mut env = make_auth_envelope("device-2");
        let req_id = "test-req-id-12345".to_owned();
        env.request_id = req_id.clone();
        let bytes = env.encode_to_vec();

        let resp = handle_rpc_request(&app, "node-1", &bytes).await;
        assert_eq!(resp.request_id, req_id);
    }

    #[tokio::test]
    async fn invalid_payload_bytes_returns_error() {
        let app = make_app();
        let resp = handle_rpc_request(&app, "node-1", b"not valid protobuf !!!").await;
        let payload = resp.payload.unwrap();
        assert!(
            matches!(payload, game101_protocol::game101::envelope::server_envelope::Payload::Error(_)),
            "expected Error response"
        );
    }

    #[tokio::test]
    async fn missing_request_id_returns_error() {
        let app = make_app();
        let mut env = make_auth_envelope("device-3");
        env.request_id = String::new();
        let bytes = env.encode_to_vec();

        let resp = handle_rpc_request(&app, "node-1", &bytes).await;
        let payload = resp.payload.unwrap();
        assert!(
            matches!(payload, game101_protocol::game101::envelope::server_envelope::Payload::Error(_))
        );
    }

    #[test]
    fn room_event_topic_uses_correct_key() {
        let room_id = "room-abc-123";
        let key = TransportTopic::RoomEvents { room_id: room_id.to_owned() }.key_expr();
        assert_eq!(key, format!("game101/v1/room/{room_id}/events"));
    }

    #[test]
    fn user_inbox_topic_uses_correct_key() {
        let user_id = "user-xyz-456";
        let key = TransportTopic::UserInbox { user_id: user_id.to_owned() }.key_expr();
        assert_eq!(key, format!("game101/v1/user/{user_id}/inbox"));
    }

    #[tokio::test]
    async fn heartbeat_returns_server_time() {
        use game101_protocol::game101::envelope::HeartbeatRequest;
        let app = make_app();
        let env = ClientEnvelope {
            request_id: "hb-1".to_owned(),
            session_id: String::new(),
            sequence: 1,
            client_time_ms: 0,
            key_id: String::new(),
            payload: Some(CPayload::Heartbeat(HeartbeatRequest { client_time_ms: 1000 })),
        };
        let bytes = env.encode_to_vec();
        let resp = handle_rpc_request(&app, "node-1", &bytes).await;
        assert_eq!(resp.request_id, "hb-1");
        let payload = resp.payload.unwrap();
        assert!(
            matches!(payload, game101_protocol::game101::envelope::server_envelope::Payload::Heartbeat(_))
        );
    }

    /// Sending a GameCommand without a valid session returns Unauthorized.
    #[tokio::test]
    async fn game_command_without_session_rejected() {
        use game101_protocol::game101::game::{GameCommandRequest, game_command_request::Command, EndTurnCommand};
        use game101_protocol::game101::common::GameId;

        let app = make_app();
        let env = ClientEnvelope {
            request_id: "cmd-1".to_owned(),
            session_id: String::new(), // no session
            sequence: 1,
            client_time_ms: 0,
            key_id: String::new(),
            payload: Some(CPayload::GameCommand(GameCommandRequest {
                game_id: Some(GameId { value: "room-x".to_owned() }),
                expected_revision: 0,
                command: Some(Command::EndTurn(EndTurnCommand {
                    player_id: Some(game101_protocol::game101::common::UserId { value: "u".into() }),
                })),
            })),
        };
        let bytes = env.encode_to_vec();
        let resp = handle_rpc_request(&app, "node-1", &bytes).await;
        let payload = resp.payload.unwrap();
        match payload {
            game101_protocol::game101::envelope::server_envelope::Payload::Error(e) => {
                assert_eq!(e.code, game101_protocol::game101::error::ErrorCode::Unauthorized as i32);
            }
            other => panic!("expected Error, got {other:?}"),
        }
    }

    /// Auth rate limit: after 5 requests in the window the 6th is rejected.
    #[tokio::test]
    async fn auth_rate_limit_blocks_after_threshold() {
        let app = make_app();
        let node_id = "node-rate-test";

        // Exhaust the Auth rate limit (5/60s).
        for i in 0..5 {
            let env = make_auth_envelope(&format!("dev-{i}"));
            let bytes = env.encode_to_vec();
            let resp = handle_rpc_request(&app, node_id, &bytes).await;
            let p = resp.payload.unwrap();
            assert!(
                !matches!(p, game101_protocol::game101::envelope::server_envelope::Payload::Error(ref e)
                    if e.code == game101_protocol::game101::error::ErrorCode::RateLimited as i32),
                "request {i} should not be rate-limited yet"
            );
        }

        // 6th request should be rate-limited.
        let env = make_auth_envelope("dev-final");
        let bytes = env.encode_to_vec();
        let resp = handle_rpc_request(&app, node_id, &bytes).await;
        let payload = resp.payload.unwrap();
        match payload {
            game101_protocol::game101::envelope::server_envelope::Payload::Error(e) => {
                assert_eq!(e.code, game101_protocol::game101::error::ErrorCode::RateLimited as i32,
                    "expected RateLimited error code");
            }
            other => panic!("expected RateLimited error, got {other:?}"),
        }
    }
}
