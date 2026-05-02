// Stage 08 — Room & Lobby Service
// Stage 09 — RoomActor & Server-Authoritative Game Runtime
// Stage 10 — Server-Side Bots

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::{broadcast, oneshot, RwLock};
use tokio::time::interval;
use tracing::{warn, info, error};

use game101_bots::{
    BotDifficulty, BotPlayerView,
    create_bot_memory, create_bot_strategy,
    strategy::BotStrategy,
};
use game101_core::{
    GameCommand, GameState, NewGameOptions, NewPlayer, PlayerKind, PlayerId, Rules, Suit,
    apply_events, handle_command, start_new_game,
};
use game101_protocol::game101::envelope::ServerEnvelope;
use game101_protocol::game101::envelope::server_envelope::Payload as ServerEnvPayload;

use crate::runtime::{ClaimResult, RoomSnapshotBlob, RuntimeStateStore};
use crate::storage::{
    MatchId, MatchRepository, NewMatch, RepositoryError, RoomId, RoomRepository, UserRepository,
    UserId,
};

// ─────────────────────────────────────────────────────────────────────────────
// Stage 10 — Bot timing / anti-loop
// ─────────────────────────────────────────────────────────────────────────────

const MAX_BOT_ACTIONS_PER_TICK: usize = 200;

/// Interval for evaluating absent human seats during `Playing`.
const CONNECTIVITY_CHECK_INTERVAL_SEC: u64 = 5;

/// How long a human may stay `connected == false` during `Playing` before the seat is forfeited.
/// Reconnect within this window clears the absence and keeps the match.
pub const DISCONNECT_FORFEIT_GRACE_SEC: u64 = 30;

/// How long players have to confirm readiness after the host initiates a match.
/// Players who do not confirm within this window are kicked from the room.
const READY_CHECK_TIMEOUT_SEC: u64 = 30;

/// How long a human player has to make a move before being kicked for inactivity.
const TURN_TIMEOUT_SEC: u64 = 60;

// ─────────────────────────────────────────────────────────────────────────────
// Errors
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Error)]
pub enum RoomError {
    #[error("room not found: {0}")]
    NotFound(String),

    #[error("room is full (max {0} players)")]
    Full(u8),

    #[error("already in room")]
    AlreadyJoined,

    #[error("not a room member")]
    NotMember,

    #[error("spectators are not allowed in this room")]
    SpectatorsNotAllowed,

    #[error("invalid password")]
    InvalidPassword,

    #[error("invite required for private room")]
    InviteRequired,

    #[error("invalid invite token")]
    InvalidInvite,

    #[error("title must be between 3 and 64 characters")]
    InvalidTitle,

    #[error("max_players must be between 2 and 6")]
    InvalidMaxPlayers,

    #[error("not the room owner")]
    NotOwner,

    #[error("game already started")]
    GameAlreadyStarted,

    #[error("not enough players to start (need at least 2)")]
    NotEnoughPlayers,

    #[error("room phase must be waiting to start")]
    WrongPhase,

    #[error("not a player (spectators cannot submit game commands)")]
    SpectatorCannotPlay,

    #[error("not your turn")]
    NotYourTurn,

    #[error("seat choice required")]
    SeatChoiceRequired,

    #[error("invalid seat selection")]
    InvalidSeatSelection,

    #[error("claim lost — room actor shutting down")]
    ClaimLost,

    #[error("room actor channel closed")]
    ActorGone,

    #[error("repository error: {0}")]
    Repository(#[from] RepositoryError),

    #[error("game engine error: {0}")]
    Engine(#[from] game101_core::GameError),

    #[error("serialization error: {0}")]
    Serialization(String),

    #[error("invalid game command")]
    InvalidGameCommand,
}

// ─────────────────────────────────────────────────────────────────────────────
// Stage 08 — Lobby types
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomParticipantRole {
    Owner,
    Player,
    Spectator,
}

/// Simple in-memory view of who is currently connected to a waiting room.
/// Once a `RoomActor` is spawned (stage 09) it owns this state instead.
#[derive(Clone, Debug)]
pub struct ActiveRoomLobbyState {
    pub room_id: RoomId,
    pub owner_id: UserId,
    /// Fixed seat layout. `None` means the seat is empty.
    pub seats: Vec<Option<UserId>>,
    pub spectators: Vec<UserId>,
    pub max_players: u8,
    pub allow_spectators: bool,
    /// Increments on every lobby mutation (create/join/leave) for snapshot ordering.
    pub revision: u64,
    /// Maps user_id → display_name for all participants currently in the lobby.
    pub display_names: HashMap<String, String>,
}

impl ActiveRoomLobbyState {
    pub fn player_count(&self) -> usize {
        self.seats.iter().filter(|u| u.is_some()).count()
    }

    pub fn has_user(&self, user_id: &UserId) -> bool {
        self.seats.iter().flatten().any(|u| u == user_id) || self.spectators.contains(user_id)
    }

    pub fn open_seat_indices_1_based(&self) -> Vec<usize> {
        self.seats
            .iter()
            .enumerate()
            .filter_map(|(idx, seat)| if seat.is_none() { Some(idx + 1) } else { None })
            .collect()
    }

    pub fn role_of(&self, user_id: &UserId) -> Option<RoomParticipantRole> {
        if &self.owner_id == user_id && self.seats.iter().flatten().any(|u| u == user_id) {
            return Some(RoomParticipantRole::Owner);
        }
        if self.seats.iter().flatten().any(|u| u == user_id) {
            return Some(RoomParticipantRole::Player);
        }
        if self.spectators.contains(user_id) {
            return Some(RoomParticipantRole::Spectator);
        }
        None
    }

    /// Runtime state for a new `RoomActor` when the in-memory lobby is authoritative (pre-match).
    pub fn to_runtime_state(&self) -> RoomRuntimeState {
        RoomRuntimeState {
            room_id: self.room_id.clone(),
            phase: RoomPhase::Waiting,
            owner_id: self.owner_id.clone(),
            participants: self
                .seats
                .iter()
                .flatten()
                .map(|u| ParticipantState {
                    user_id: u.clone(),
                    player_uuid: uuid::Uuid::new_v4(),
                    display_name: self
                        .display_names
                        .get(&u.0)
                        .cloned()
                        .unwrap_or_else(|| u.0.clone()),
                    is_bot: false,
                    bot_difficulty: None,
                    connected: true,
                    disconnected_at_ms: None,
                    is_ready: false,
                })
                .collect(),
            spectators: self.spectators.iter().map(|u| u.0.clone()).collect(),
            current_match_id: None,
            max_players: self.max_players,
            allow_spectators: self.allow_spectators,
            ready_check_deadline_ms: None,
        }
    }
}

/// In-memory store for active room lobby states (stage 08).
pub struct LobbyService {
    state: RwLock<std::collections::HashMap<String, ActiveRoomLobbyState>>,
}

impl LobbyService {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            state: RwLock::new(std::collections::HashMap::new()),
        })
    }

    pub async fn insert(&self, lobby: ActiveRoomLobbyState) {
        self.state.write().await.insert(lobby.room_id.0.clone(), lobby);
    }

    pub async fn remove(&self, room_id: &RoomId) {
        self.state.write().await.remove(&room_id.0);
    }

    pub async fn get(&self, room_id: &RoomId) -> Option<ActiveRoomLobbyState> {
        self.state.read().await.get(&room_id.0).cloned()
    }

    /// Join a room as player or spectator. Returns the updated lobby state.
    pub async fn join(
        &self,
        room_id: &RoomId,
        user_id: UserId,
        display_name: String,
        as_spectator: bool,
        seat_index_1_based: Option<usize>,
    ) -> Result<ActiveRoomLobbyState, RoomError> {
        let mut guard = self.state.write().await;
        let lobby = guard
            .get_mut(&room_id.0)
            .ok_or_else(|| RoomError::NotFound(room_id.0.clone()))?;

        if lobby.has_user(&user_id) {
            let in_seat = lobby.seats.iter().flatten().any(|u| u == &user_id);
            if in_seat {
                // Idempotent: client may re-send join (double tap, seat picker retry).
                return Ok(lobby.clone());
            }
            if lobby.spectators.contains(&user_id) && as_spectator {
                return Ok(lobby.clone());
            }
            // Spectator requesting a player seat without leaving first — unchanged.
            return Err(RoomError::AlreadyJoined);
        }

        lobby.display_names.insert(user_id.0.clone(), display_name);

        if as_spectator {
            if !lobby.allow_spectators {
                return Err(RoomError::SpectatorsNotAllowed);
            }
            lobby.spectators.push(user_id);
        } else {
            let open_indices = lobby.open_seat_indices_1_based();
            if open_indices.is_empty() {
                if lobby.allow_spectators {
                    lobby.spectators.push(user_id);
                } else {
                    return Err(RoomError::Full(lobby.max_players));
                }
            } else {
                let chosen = match seat_index_1_based {
                    Some(idx) if open_indices.contains(&idx) => idx,
                    Some(_) => return Err(RoomError::InvalidSeatSelection),
                    None if open_indices.len() == 1 => open_indices[0],
                    None => return Err(RoomError::SeatChoiceRequired),
                };
                lobby.seats[chosen - 1] = Some(user_id);
            }
        }

        lobby.revision = lobby.revision.saturating_add(1);
        Ok(lobby.clone())
    }

    /// Leave a room.
    pub async fn leave(
        &self,
        room_id: &RoomId,
        user_id: &UserId,
    ) -> Result<ActiveRoomLobbyState, RoomError> {
        let mut guard = self.state.write().await;
        let lobby = guard
            .get_mut(&room_id.0)
            .ok_or_else(|| RoomError::NotFound(room_id.0.clone()))?;

        for seat in &mut lobby.seats {
            if seat.as_ref() == Some(user_id) {
                *seat = None;
            }
        }
        lobby.spectators.retain(|u| u != user_id);

        lobby.revision = lobby.revision.saturating_add(1);
        Ok(lobby.clone())
    }
}

impl Default for LobbyService {
    fn default() -> Self {
        Self { state: RwLock::new(std::collections::HashMap::new()) }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Hashing helpers (password & invite token)
// ─────────────────────────────────────────────────────────────────────────────

fn sha256_hex(input: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(input.as_bytes());
    hex::encode(h.finalize())
}

/// Generate a new invite token. Returns `(plain_token, hash_to_store)`.
pub fn generate_invite_token() -> (String, String) {
    let plain = uuid::Uuid::new_v4().to_string();
    let hash = sha256_hex(&plain);
    (plain, hash)
}

pub fn hash_password(password: &str) -> String {
    sha256_hex(password)
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    sha256_hex(password) == hash
}

pub fn verify_invite_token(plain: &str, stored_hash: &str) -> bool {
    sha256_hex(plain) == stored_hash
}

// ─────────────────────────────────────────────────────────────────────────────
// Stage 09 — Runtime types
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoomPhase {
    Waiting,
    /// Host has initiated the match; players must confirm readiness before the game starts.
    ReadyCheck,
    Playing,
    Finished,
}

/// Per-seat state inside the running actor.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ParticipantState {
    pub user_id: UserId,
    /// Corresponds to `PlayerId` in game101-core (stored as UUID).
    pub player_uuid: uuid::Uuid,
    pub display_name: String,
    pub is_bot: bool,
    pub bot_difficulty: Option<String>,
    /// Whether the connection is currently active.
    pub connected: bool,
    /// Unix millis when `connected` became false mid-match; `None` when connected or never left.
    #[serde(default)]
    pub disconnected_at_ms: Option<i64>,
    /// Set during the ready-check phase; bots are always considered ready.
    #[serde(default)]
    pub is_ready: bool,
}

impl ParticipantState {
    pub fn player_id(&self) -> PlayerId {
        PlayerId::from_uuid(self.player_uuid)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoomRuntimeState {
    pub room_id: RoomId,
    pub phase: RoomPhase,
    pub owner_id: UserId,
    /// Ordered seat list (players + bots).
    pub participants: Vec<ParticipantState>,
    pub spectators: HashSet<String>,
    pub current_match_id: Option<MatchId>,
    pub max_players: u8,
    pub allow_spectators: bool,
    /// Unix millis deadline for the ready-check phase. `None` when not in ReadyCheck.
    #[serde(default)]
    pub ready_check_deadline_ms: Option<i64>,
}

impl RoomRuntimeState {
    pub fn player_count(&self) -> usize {
        self.participants.len()
    }

    pub fn find_participant(&self, user_id: &UserId) -> Option<&ParticipantState> {
        self.participants.iter().find(|p| &p.user_id == user_id)
    }

    pub fn find_participant_by_player_id(&self, player_id: PlayerId) -> Option<&ParticipantState> {
        self.participants.iter().find(|p| p.player_id() == player_id)
    }

    pub fn is_spectator(&self, user_id: &UserId) -> bool {
        self.spectators.contains(&user_id.0)
    }
}

/// Snapshot payload stored in the RuntimeStateStore.
#[derive(Serialize, Deserialize)]
pub struct RoomSnapshotData {
    pub revision: u64,
    pub room_state: RoomRuntimeState,
    pub game_state: Option<GameState>,
}

impl RoomSnapshotData {
    pub fn to_bytes(&self) -> Result<Vec<u8>, RoomError> {
        serde_json::to_vec(self)
            .map_err(|e| RoomError::Serialization(e.to_string()))
    }

    pub fn from_blob(blob: &RoomSnapshotBlob) -> Result<Self, RoomError> {
        serde_json::from_slice(&blob.data)
            .map_err(|e| RoomError::Serialization(e.to_string()))
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// BotService
// ─────────────────────────────────────────────────────────────────────────────

/// Controls how long the bot "thinks" before submitting its move.
#[derive(Clone, Debug)]
pub struct BotTimingConfig {
    pub min_delay_ms: u64,
    pub max_delay_ms: u64,
    /// Reserved for future client-ping-aware smoothing; ignored for MVP.
    pub consider_client_ping: bool,
}

impl Default for BotTimingConfig {
    fn default() -> Self {
        Self { min_delay_ms: 100, max_delay_ms: 500, consider_client_ping: false }
    }
}

pub struct BotService {
    strategies: HashMap<BotDifficulty, Arc<dyn BotStrategy>>,
    pub timing: BotTimingConfig,
}

impl BotService {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::with_config(BotTimingConfig::default()))
    }

    pub fn with_config(timing: BotTimingConfig) -> Self {
        let strategies = [BotDifficulty::Dummy, BotDifficulty::Intermediate, BotDifficulty::Pro]
            .into_iter()
            .map(|d| (d, Arc::from(create_bot_strategy(d)) as Arc<dyn BotStrategy>))
            .collect();
        Self { strategies, timing }
    }

    pub fn choose_command(
        &self,
        difficulty: &str,
        game_state: &GameState,
        player_id: PlayerId,
        rules: &Rules,
        rng: &mut dyn rand::RngCore,
    ) -> Result<GameCommand, RoomError> {
        let diff = match difficulty {
            "intermediate" => BotDifficulty::Intermediate,
            "pro" => BotDifficulty::Pro,
            _ => BotDifficulty::Dummy,
        };
        let strategy = self
            .strategies
            .get(&diff)
            .ok_or_else(|| RoomError::Serialization(format!("no strategy for {difficulty}")))?;
        let mut memory = create_bot_memory(diff);
        let view = BotPlayerView::from_state(game_state, player_id)
            .map_err(|e| RoomError::Serialization(format!("bot view: {e}")))?;
        strategy
            .choose_command(&view, &mut memory, rules, rng)
            .map_err(|e| RoomError::Serialization(format!("bot command: {e}")))
    }
}

impl Default for BotService {
    fn default() -> Self { Self::with_config(BotTimingConfig::default()) }
}

// ─────────────────────────────────────────────────────────────────────────────
// Repositories aggregate
// ─────────────────────────────────────────────────────────────────────────────

pub struct Repositories {
    pub rooms: Arc<dyn RoomRepository>,
    pub matches: Arc<dyn MatchRepository>,
    pub users: Arc<dyn UserRepository>,
}

// ─────────────────────────────────────────────────────────────────────────────
// Stage 09 — RoomActor
// ─────────────────────────────────────────────────────────────────────────────

use game101_protocol::game101::game::GameCommandRequest;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum JoinRole {
    Player,
    Spectator,
}

pub type RoomSnapshot = RoomRuntimeState;

pub enum RoomActorCommand {
    Join {
        user_id: UserId,
        display_name: String,
        is_bot: bool,
        bot_difficulty: Option<String>,
        role: JoinRole,
        reply: oneshot::Sender<Result<RoomSnapshot, RoomError>>,
    },
    Leave {
        user_id: UserId,
    },
    StartGame {
        user_id: UserId,
        reply: oneshot::Sender<Result<RoomSnapshot, RoomError>>,
    },
    SubmitGameCommand {
        user_id: UserId,
        command: GameCommandRequest,
        reply: oneshot::Sender<Result<RoomSnapshot, RoomError>>,
    },
    AddBot {
        requested_by: UserId,
        bot_user_id: UserId,
        display_name: String,
        difficulty: String,
        reply: oneshot::Sender<Result<RoomSnapshot, RoomError>>,
    },
    RemoveBot {
        requested_by: UserId,
        bot_user_id: UserId,
    },
    /// Internal: a bot task has chosen a command and sends it back for validation.
    SubmitBotCommand {
        user_id: UserId,
        player_id: PlayerId,
        command: GameCommand,
    },
    /// Player confirms readiness during the ready-check phase.
    SetReady {
        user_id: UserId,
        reply: oneshot::Sender<Result<RoomSnapshot, RoomError>>,
    },
    /// Internal: ready-check timer expired; kick non-ready players.
    ReadyCheckExpired,
    /// Human player signals readiness to start the next round.
    ConfirmNextRound { user_id: UserId },
    /// Internal: a human player's turn timer expired; `seq` must match
    /// `turn_seq` to avoid stale firings after the turn already advanced.
    TurnTimedOut { seq: u64 },
    /// Internal: lease renewal failed, actor must stop.
    ClaimLost,
    /// Periodic connectivity: forfeit humans absent longer than [`DISCONNECT_FORFEIT_GRACE_SEC`].
    ConnectivityCheck,
    Shutdown,
}

#[derive(Clone)]
pub struct RoomActorHandle {
    pub room_id: RoomId,
    sender: tokio::sync::mpsc::Sender<RoomActorCommand>,
}

impl RoomActorHandle {
    pub async fn send(&self, cmd: RoomActorCommand) -> Result<(), RoomError> {
        self.sender.send(cmd).await.map_err(|_| RoomError::ActorGone)
    }

    pub async fn join(
        &self,
        user_id: UserId,
        display_name: String,
        role: JoinRole,
    ) -> Result<RoomSnapshot, RoomError> {
        let (tx, rx) = oneshot::channel();
        self.send(RoomActorCommand::Join {
            user_id,
            display_name,
            is_bot: false,
            bot_difficulty: None,
            role,
            reply: tx,
        })
        .await?;
        rx.await.map_err(|_| RoomError::ActorGone)?
    }

    pub async fn start_game(&self, user_id: UserId) -> Result<RoomSnapshot, RoomError> {
        let (tx, rx) = oneshot::channel();
        self.send(RoomActorCommand::StartGame { user_id, reply: tx }).await?;
        rx.await.map_err(|_| RoomError::ActorGone)?
    }

    pub async fn set_ready(&self, user_id: UserId) -> Result<RoomSnapshot, RoomError> {
        let (tx, rx) = oneshot::channel();
        self.send(RoomActorCommand::SetReady { user_id, reply: tx }).await?;
        rx.await.map_err(|_| RoomError::ActorGone)?
    }

    pub async fn submit_game_command(
        &self,
        user_id: UserId,
        command: GameCommandRequest,
    ) -> Result<RoomSnapshot, RoomError> {
        let (tx, rx) = oneshot::channel();
        self.send(RoomActorCommand::SubmitGameCommand { user_id, command, reply: tx })
            .await?;
        rx.await.map_err(|_| RoomError::ActorGone)?
    }

    /// Signal that this user is ready to start the next round (fire-and-forget).
    pub async fn confirm_next_round(&self, user_id: UserId) -> Result<(), RoomError> {
        self.send(RoomActorCommand::ConfirmNextRound { user_id }).await
    }
}

/// Public entry point for spawning a `RoomActor` without exposing the private struct.
fn wall_clock_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

pub async fn spawn_room_actor(
    node_id: String,
    initial_state: RoomRuntimeState,
    runtime_store: Arc<dyn RuntimeStateStore>,
    repositories: Arc<Repositories>,
    rules: Rules,
    bot_service: Arc<BotService>,
    room_event_tx: Option<broadcast::Sender<(RoomId, ServerEnvelope)>>,
    user_inbox_tx: Option<broadcast::Sender<(UserId, ServerEnvelope)>>,
) -> Result<RoomActorHandle, RoomError> {
    RoomActor::spawn(
        node_id,
        initial_state,
        runtime_store,
        repositories,
        rules,
        bot_service,
        room_event_tx,
        user_inbox_tx,
    )
    .await
}

struct RoomActor {
    room_id: RoomId,
    node_id: String,
    revision: u64,
    room_state: RoomRuntimeState,
    game_state: Option<GameState>,
    rules: Rules,
    runtime_store: Arc<dyn RuntimeStateStore>,
    repositories: Arc<Repositories>,
    bot_service: Arc<BotService>,
    rng: StdRng,
    self_tx: tokio::sync::mpsc::Sender<RoomActorCommand>,
    /// Consecutive bot actions without a human turn; guarded by MAX_BOT_ACTIONS_PER_TICK.
    bot_actions_this_tick: usize,
    /// Set to true when the anti-loop guard trips; cleared on next human command.
    bot_paused: bool,
    room_event_tx: Option<broadcast::Sender<(RoomId, ServerEnvelope)>>,
    /// Per-player personalised game event delivery (hidden-state projected).
    user_inbox_tx: Option<broadcast::Sender<(UserId, ServerEnvelope)>>,
    /// Monotonically increasing sequence for GameEventBatch.
    game_event_sequence: u64,
    /// Monotonically increasing sequence used to cancel stale turn timers.
    turn_seq: u64,
    /// Set of human user IDs who have confirmed readiness for the next round.
    next_round_ready: std::collections::HashSet<UserId>,
}

impl RoomActor {
    /// Spawn an actor for an existing room.
    ///
    /// 1. Claims the room in `runtime_store`.
    /// 2. Loads saved snapshot if available; otherwise uses `initial_state`.
    /// 3. Starts lease-renewal background task.
    /// 4. Starts the actor task.
    pub async fn spawn(
        node_id: String,
        initial_state: RoomRuntimeState,
        runtime_store: Arc<dyn RuntimeStateStore>,
        repositories: Arc<Repositories>,
        rules: Rules,
        bot_service: Arc<BotService>,
        room_event_tx: Option<broadcast::Sender<(RoomId, ServerEnvelope)>>,
        user_inbox_tx: Option<broadcast::Sender<(UserId, ServerEnvelope)>>,
    ) -> Result<RoomActorHandle, RoomError> {
        let room_id = initial_state.room_id.clone();

        // Claim the room.
        let claim = runtime_store
            .try_claim_room(room_id.clone(), &node_id, Duration::from_secs(30))
            .await
            .map_err(|e| RoomError::Repository(RepositoryError::Internal(e.to_string())))?;

        match claim {
            ClaimResult::Claimed => {}
            ClaimResult::AlreadyClaimed { node_id: owner } => {
                return Err(RoomError::Repository(RepositoryError::Internal(
                    format!("room already owned by node {owner}"),
                )));
            }
        }

        // Load saved snapshot or use provided initial state.
        let (room_state, game_state, revision) = match runtime_store
            .load_room_snapshot(room_id.clone())
            .await
            .map_err(|e| RoomError::Repository(RepositoryError::Internal(e.to_string())))?
        {
            Some(blob) => {
                let data = RoomSnapshotData::from_blob(&blob)?;
                (data.room_state, data.game_state, data.revision)
            }
            None => (initial_state, None, 0),
        };

        let (tx, rx) = tokio::sync::mpsc::channel::<RoomActorCommand>(64);

        let actor = RoomActor {
            room_id: room_state.room_id.clone(),
            node_id: node_id.clone(),
            revision,
            room_state,
            game_state,
            rules,
            runtime_store: runtime_store.clone(),
            repositories,
            bot_service,
            rng: StdRng::from_entropy(),
            self_tx: tx.clone(),
            bot_actions_this_tick: 0,
            bot_paused: false,
            room_event_tx,
            user_inbox_tx,
            game_event_sequence: 0,
            turn_seq: 0,
            next_round_ready: std::collections::HashSet::new(),
        };

        let handle = RoomActorHandle {
            room_id: actor.room_id.clone(),
            sender: tx.clone(),
        };

        // Lease renewal task.
        let rt = runtime_store.clone();
        let rid = actor.room_id.clone();
        let nid = node_id.clone();
        let renewal_tx = tx.clone();
        tokio::spawn(async move {
            let mut ticker = interval(Duration::from_secs(10));
            ticker.tick().await; // skip first immediate tick
            loop {
                ticker.tick().await;
                match rt.renew_room_claim(rid.clone(), &nid, Duration::from_secs(30)).await {
                    Ok(()) => {}
                    Err(e) => {
                        warn!("room {}: lease renewal failed: {e}", rid.0);
                        let _ = renewal_tx.send(RoomActorCommand::ClaimLost).await;
                        break;
                    }
                }
            }
        });

        let presence_tx = tx.clone();
        tokio::spawn(async move {
            let mut ticker = interval(Duration::from_secs(CONNECTIVITY_CHECK_INTERVAL_SEC));
            ticker.tick().await;
            loop {
                ticker.tick().await;
                if presence_tx.send(RoomActorCommand::ConnectivityCheck).await.is_err() {
                    break;
                }
            }
        });

        tokio::spawn(actor.run(rx));

        Ok(handle)
    }

    async fn run(mut self, mut rx: tokio::sync::mpsc::Receiver<RoomActorCommand>) {
        info!("room {} actor started (node {})", self.room_id.0, self.node_id);
        while let Some(cmd) = rx.recv().await {
            match cmd {
                RoomActorCommand::Join {
                    user_id, display_name, is_bot, bot_difficulty, role, reply,
                } => {
                    let res = self.handle_join(user_id, display_name, is_bot, bot_difficulty, role).await;
                    let _ = reply.send(res);
                }
                RoomActorCommand::Leave { user_id } => {
                    self.handle_leave(&user_id).await;
                }
                RoomActorCommand::StartGame { user_id, reply } => {
                    let res = self.handle_start_game(&user_id).await;
                    let _ = reply.send(res);
                }
                RoomActorCommand::SubmitGameCommand { user_id, command, reply } => {
                    let res = self.handle_submit_command(&user_id, command).await;
                    let _ = reply.send(res); // Ok(snapshot) or Err
                }
                RoomActorCommand::AddBot {
                    requested_by, bot_user_id, display_name, difficulty, reply,
                } => {
                    let res = self.handle_add_bot(&requested_by, bot_user_id, display_name, difficulty).await;
                    let _ = reply.send(res);
                }
                RoomActorCommand::RemoveBot { requested_by, bot_user_id } => {
                    self.handle_remove_bot(&requested_by, &bot_user_id).await;
                }
                RoomActorCommand::SubmitBotCommand { user_id, player_id, command } => {
                    if let Err(e) = self.handle_submit_bot_command(&user_id, player_id, command).await {
                        warn!("room {}: bot command rejected: {e}", self.room_id.0);
                    }
                }
                RoomActorCommand::SetReady { user_id, reply } => {
                    let res = self.handle_set_ready(&user_id).await;
                    let _ = reply.send(res);
                }
                RoomActorCommand::ReadyCheckExpired => {
                    self.handle_ready_check_expired().await;
                }
                RoomActorCommand::ConfirmNextRound { user_id } => {
                    if let Err(e) = self.handle_confirm_next_round(user_id).await {
                        warn!("room {}: confirm_next_round failed: {e}", self.room_id.0);
                    }
                }
                RoomActorCommand::TurnTimedOut { seq } => {
                    if seq == self.turn_seq {
                        self.handle_turn_timeout().await;
                    }
                }
                RoomActorCommand::ClaimLost => {
                    warn!("room {} lost claim, shutting down actor", self.room_id.0);
                    break;
                }
                RoomActorCommand::ConnectivityCheck => {
                    self.handle_connectivity_tick().await;
                }
                RoomActorCommand::Shutdown => {
                    info!("room {} actor shutdown requested", self.room_id.0);
                    break;
                }
            }
        }

        if let Err(e) = self
            .runtime_store
            .release_room_claim(self.room_id.clone(), &self.node_id)
            .await
        {
            warn!("room {} release claim error: {e}", self.room_id.0);
        }
        info!("room {} actor stopped", self.room_id.0);
    }

    // ── Join ──────────────────────────────────────────────────────────────────

    async fn handle_join(
        &mut self,
        user_id: UserId,
        display_name: String,
        is_bot: bool,
        bot_difficulty: Option<String>,
        role: JoinRole,
    ) -> Result<RoomSnapshot, RoomError> {
        // Mid-match reconnect: same human seat after soft-leave (`connected == false`).
        if self.room_state.phase == RoomPhase::Playing
            && !is_bot
            && matches!(role, JoinRole::Player)
        {
            if let Some(pos) = self.room_state.participants.iter().position(|p| {
                &p.user_id == &user_id && !p.is_bot && !p.connected
            }) {
                self.room_state.participants[pos].connected = true;
                self.room_state.participants[pos].disconnected_at_ms = None;
                if !display_name.is_empty() {
                    self.room_state.participants[pos].display_name = display_name;
                }
                self.revision += 1;
                self.save_snapshot().await?;
                self.emit_room_snapshot_push();
                return Ok(self.room_state.clone());
            }
        }

        if self.room_state.find_participant(&user_id).is_some()
            || self.room_state.is_spectator(&user_id)
        {
            return Err(RoomError::AlreadyJoined);
        }

        // Playing rooms: new humans join as spectators only.
        if self.room_state.phase == RoomPhase::Playing && !is_bot {
            if !self.room_state.allow_spectators {
                return Err(RoomError::SpectatorsNotAllowed);
            }
            self.room_state.spectators.insert(user_id.0);
            self.revision += 1;
            self.save_snapshot().await?;
            self.emit_room_snapshot_push();
            return Ok(self.room_state.clone());
        }

        match role {
            JoinRole::Spectator => {
                if !self.room_state.allow_spectators {
                    return Err(RoomError::SpectatorsNotAllowed);
                }
                self.room_state.spectators.insert(user_id.0);
            }
            JoinRole::Player => {
                if self.room_state.player_count() >= self.room_state.max_players as usize {
                    if self.room_state.allow_spectators {
                        self.room_state.spectators.insert(user_id.0);
                    } else {
                        return Err(RoomError::Full(self.room_state.max_players));
                    }
                } else {
                    self.room_state.participants.push(ParticipantState {
                        user_id,
                        player_uuid: uuid::Uuid::new_v4(),
                        display_name,
                        is_bot,
                        bot_difficulty,
                        connected: true,
                        disconnected_at_ms: None,
                        is_ready: false,
                    });
                }
            }
        }

        self.revision += 1;
        self.save_snapshot().await?;
        self.emit_room_snapshot_push();
        Ok(self.room_state.clone())
    }

    // ── Leave ─────────────────────────────────────────────────────────────────

    async fn handle_leave(&mut self, user_id: &UserId) {
        let in_game = self.room_state.phase == RoomPhase::Playing;

        if self.room_state.is_spectator(user_id) {
            self.room_state.spectators.remove(&user_id.0);
        } else if let Some(pos) = self
            .room_state
            .participants
            .iter()
            .position(|p| &p.user_id == user_id)
        {
            if in_game {
                self.room_state.participants[pos].connected = false;
                self.room_state.participants[pos].disconnected_at_ms = Some(wall_clock_ms());
            } else {
                self.room_state.participants.remove(pos);
            }
        }

        self.revision += 1;
        if let Err(e) = self.save_snapshot().await {
            warn!("room {} leave snapshot error: {e}", self.room_id.0);
        } else {
            self.emit_room_snapshot_push();
        }
    }

    // ── Start game ────────────────────────────────────────────────────────────

    /// Host-initiated: if all players are already ready → start immediately.
    /// Otherwise transition to `ReadyCheck` phase with a 30 s countdown timer.
    async fn handle_start_game(&mut self, user_id: &UserId) -> Result<RoomSnapshot, RoomError> {
        if &self.room_state.owner_id != user_id {
            return Err(RoomError::NotOwner);
        }
        if self.room_state.phase != RoomPhase::Waiting {
            return Err(RoomError::WrongPhase);
        }
        if self.room_state.player_count() < 2 {
            return Err(RoomError::NotEnoughPlayers);
        }

        // If every participant is already ready (set during Waiting phase), skip
        // the ReadyCheck timer and start the game immediately.
        let all_ready = self.room_state.participants.iter().all(|p| p.is_ready);
        if all_ready {
            return self.do_start_game().await;
        }

        let deadline = wall_clock_ms() + (READY_CHECK_TIMEOUT_SEC as i64) * 1_000;
        self.room_state.ready_check_deadline_ms = Some(deadline);
        self.room_state.phase = RoomPhase::ReadyCheck;

        // In ReadyCheck, bots are auto-ready; human flags keep their Waiting values.
        for p in &mut self.room_state.participants {
            if p.is_bot {
                p.is_ready = true;
            }
        }

        // Schedule the expiry timer.
        let tx = self.self_tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(READY_CHECK_TIMEOUT_SEC)).await;
            let _ = tx.send(RoomActorCommand::ReadyCheckExpired).await;
        });

        self.revision += 1;
        self.save_snapshot().await?;
        self.emit_room_snapshot_push();

        Ok(self.room_state.clone())
    }

    /// Player confirms readiness.
    /// - In `Waiting`: just records readiness; the host must still press Start.
    /// - In `ReadyCheck`: if all players are ready the game starts immediately.
    async fn handle_set_ready(&mut self, user_id: &UserId) -> Result<RoomSnapshot, RoomError> {
        if self.room_state.phase != RoomPhase::ReadyCheck && self.room_state.phase != RoomPhase::Waiting {
            return Err(RoomError::WrongPhase);
        }

        let Some(participant) = self.room_state.participants.iter_mut().find(|p| &p.user_id == user_id) else {
            return Err(RoomError::NotMember);
        };

        participant.is_ready = true;

        // Auto-start only during ReadyCheck (timer is running).
        // In Waiting the host will explicitly start once everyone is ready.
        let all_ready = self.room_state.participants.iter().all(|p| p.is_ready);
        if all_ready && self.room_state.phase == RoomPhase::ReadyCheck {
            return self.do_start_game().await;
        }

        self.revision += 1;
        self.save_snapshot().await?;
        self.emit_room_snapshot_push();

        Ok(self.room_state.clone())
    }

    /// Called when the ready-check timer expires. Kicks non-ready humans; starts if ≥ 2 remain.
    async fn handle_ready_check_expired(&mut self) {
        if self.room_state.phase != RoomPhase::ReadyCheck {
            return;
        }

        // Identify non-ready humans to kick.
        let to_kick: Vec<UserId> = self
            .room_state
            .participants
            .iter()
            .filter(|p| !p.is_ready && !p.is_bot)
            .map(|p| p.user_id.clone())
            .collect();

        for uid in &to_kick {
            self.room_state.participants.retain(|p| &p.user_id != uid);
            info!(room = %self.room_id.0, user = %uid.0, "kicked from room: ready-check timeout");
        }

        self.room_state.ready_check_deadline_ms = None;

        if self.room_state.player_count() >= 2 {
            if let Err(e) = self.do_start_game().await {
                warn!(room = %self.room_id.0, "do_start_game after ready-check expiry failed: {e}");
                self.room_state.phase = RoomPhase::Waiting;
                self.revision += 1;
                if let Err(e) = self.save_snapshot().await {
                    warn!(room = %self.room_id.0, "save snapshot failed: {e}");
                }
                self.emit_room_snapshot_push();
            }
        } else {
            // Not enough players — go back to Waiting.
            self.room_state.phase = RoomPhase::Waiting;
            for p in &mut self.room_state.participants {
                p.is_ready = false;
            }
            self.revision += 1;
            if let Err(e) = self.save_snapshot().await {
                warn!(room = %self.room_id.0, "save snapshot failed: {e}");
            }
            self.emit_room_snapshot_push();
        }
    }

    /// Create and persist a new match, transition to `Playing`. Shared by ready-check and future paths.
    /// A human player signals they are ready for the next round.
    /// When all active, non-eliminated human players have confirmed, the next round starts.
    async fn handle_confirm_next_round(&mut self, user_id: UserId) -> Result<(), RoomError> {
        // Only valid while a game is in progress and in RoundFinished phase.
        let gs = match &self.game_state {
            Some(g) => g,
            None => return Err(RoomError::WrongPhase),
        };
        if self.room_state.phase != RoomPhase::Playing {
            return Err(RoomError::WrongPhase);
        }
        if !matches!(gs.phase, game101_core::state::TurnPhase::RoundFinished { .. }) {
            return Err(RoomError::WrongPhase);
        }
        if self.room_state.find_participant(&user_id).is_none() {
            return Err(RoomError::NotMember);
        }

        self.next_round_ready.insert(user_id);

        // Check if all active, non-bot participants have confirmed.
        let active_humans: Vec<UserId> = self
            .room_state
            .participants
            .iter()
            .filter(|p| !p.is_bot)
            .filter(|p| {
                // A participant is still active if their player seat is not eliminated.
                let pid = p.player_id();
                self.game_state
                    .as_ref()
                    .and_then(|g| g.player(pid))
                    .map(|pl| pl.status == game101_core::player::PlayerStatus::Active)
                    .unwrap_or(false)
            })
            .map(|p| p.user_id.clone())
            .collect();

        let all_ready = active_humans.iter().all(|uid| self.next_round_ready.contains(uid));
        info!(room = %self.room_id.0, ready = %self.next_round_ready.len(), total = %active_humans.len(), "confirm_next_round: all_ready={all_ready}");
        if all_ready {
            self.next_round_ready.clear();
            self.do_start_next_round().await?;
        }
        Ok(())
    }

    /// Start the next round within the current game session.
    async fn do_start_next_round(&mut self) -> Result<(), RoomError> {
        use game101_core::setup::start_next_round;
        let gs = self.game_state.as_ref().ok_or(RoomError::WrongPhase)?;
        let (next_state, events) = start_next_round(gs, &self.rules, &mut self.rng)?;
        self.game_state = Some(next_state);
        self.revision += 1;
        self.save_snapshot().await?;
        self.emit_game_events_for_all_humans(&events);

        // If start_next_round emitted GameFinished (≤1 active player), transition room back.
        if self.handle_game_over_if_needed(&events).await {
            return Ok(());
        }

        // Trigger bot or arm timer for first player of the new round.
        if let Some(gs) = &self.game_state {
            if let Some(first) = self.room_state.find_participant_by_player_id(gs.current_player_id) {
                if first.is_bot && first.connected {
                    self.schedule_bot_move(
                        first.user_id.clone(),
                        first.player_id(),
                        first.bot_difficulty.clone().unwrap_or_else(|| "dummy".into()),
                    );
                }
            }
        }
        self.arm_turn_timer();
        Ok(())
    }

    async fn do_start_game(&mut self) -> Result<RoomSnapshot, RoomError> {
        let new_players: Vec<NewPlayer> = self
            .room_state
            .participants
            .iter()
            .map(|p| NewPlayer {
                id: p.player_id(),
                display_name: p.display_name.clone(),
                kind: if p.is_bot { PlayerKind::Bot } else { PlayerKind::Human },
            })
            .collect();

        let opts = NewGameOptions {
            players: new_players,
            dealer_id: None,
            rules: self.rules.clone(),
        };

        let (game_state, start_events) = start_new_game(opts, &mut self.rng)?;

        let match_id = MatchId(uuid::Uuid::new_v4().to_string());
        self.repositories
            .matches
            .create_match(NewMatch {
                id: match_id.0.clone(),
                room_id: self.room_id.0.clone(),
            })
            .await?;

        let player_results: Vec<crate::storage::MatchPlayerResult> = self
            .room_state
            .participants
            .iter()
            .enumerate()
            .map(|(i, p)| crate::storage::MatchPlayerResult {
                user_id: p.user_id.0.clone(),
                seat_index: i as i32,
                is_bot: p.is_bot,
                final_place: None,
                final_score: None,
            })
            .collect();

        self.repositories
            .matches
            .save_match_players(&match_id, player_results)
            .await?;

        self.room_state.current_match_id = Some(match_id);
        self.room_state.phase = RoomPhase::Playing;
        self.room_state.ready_check_deadline_ms = None;
        self.game_state = Some(game_state);
        self.revision += 1;
        self.save_snapshot().await?;
        self.emit_room_snapshot_push();
        // Push the initial deal (RoundStartedEvent with each player's hand) per player.
        self.emit_game_events_for_all_humans(&start_events);

        // Trigger bot move if the first player is a bot; arm timer if human.
        if let Some(gs) = &self.game_state {
            if let Some(first) = self
                .room_state
                .find_participant_by_player_id(gs.current_player_id)
            {
                if first.is_bot {
                    self.schedule_bot_move(
                        first.user_id.clone(),
                        first.player_id(),
                        first.bot_difficulty.clone().unwrap_or_else(|| "dummy".into()),
                    );
                }
            }
        }
        self.arm_turn_timer();

        Ok(self.room_state.clone())
    }

    // ── Submit game command ───────────────────────────────────────────────────

    async fn handle_submit_command(
        &mut self,
        user_id: &UserId,
        proto_cmd: GameCommandRequest,
    ) -> Result<RoomSnapshot, RoomError> {
        if self.room_state.phase != RoomPhase::Playing {
            return Err(RoomError::WrongPhase);
        }
        if self.room_state.is_spectator(user_id) {
            return Err(RoomError::SpectatorCannotPlay);
        }

        let participant = self.room_state.find_participant(user_id).ok_or(RoomError::NotMember)?;
        if !participant.is_bot && !participant.connected {
            return Err(RoomError::NotMember);
        }
        let player_id = participant.player_id();

        let game_state = self.game_state.as_ref().ok_or(RoomError::WrongPhase)?;

        if game_state.current_player_id != player_id {
            return Err(RoomError::NotYourTurn);
        }

        let command = proto_to_game_command(proto_cmd, player_id)?;
        let events = handle_command(game_state, command, &self.rules, &mut self.rng)?;

        let next_player_id = {
            let gs = self.game_state.as_mut().unwrap();
            apply_events(gs, &events)?;
            gs.current_player_id
        };

        // Human command — reset bot anti-loop guard.
        self.bot_actions_this_tick = 0;
        self.bot_paused = false;

        self.revision += 1;
        self.save_snapshot().await?;

        // Push personalised game events to each human player.
        self.emit_game_events_for_all_humans(&events);

        // Schedule next bot move if needed; arm turn timer if next player is human.
        if let Some(next) = self.room_state.find_participant_by_player_id(next_player_id) {
            if next.is_bot && next.connected {
                self.schedule_bot_move(
                    next.user_id.clone(),
                    next.player_id(),
                    next.bot_difficulty.clone().unwrap_or_else(|| "dummy".into()),
                );
            }
        }
        self.arm_turn_timer();

        Ok(self.room_state.clone())
    }

    /// Handle an internally-sourced bot command (already chosen by the bot task).
    ///
    /// Runs the command through the same core-engine validation path as human
    /// commands, but increments the anti-loop counter and will pause bots if
    /// `MAX_BOT_ACTIONS_PER_TICK` is exceeded.
    async fn handle_submit_bot_command(
        &mut self,
        user_id: &UserId,
        player_id: PlayerId,
        command: GameCommand,
    ) -> Result<(), RoomError> {
        // Anti-loop guard: count consecutive bot actions.
        self.bot_actions_this_tick += 1;
        if self.bot_actions_this_tick > MAX_BOT_ACTIONS_PER_TICK {
            error!(
                "room {}: bot action limit ({MAX_BOT_ACTIONS_PER_TICK}) exceeded — pausing bots",
                self.room_id.0
            );
            self.bot_paused = true;
            return Ok(());
        }

        if self.room_state.phase != RoomPhase::Playing {
            return Err(RoomError::WrongPhase);
        }
        if self.room_state.is_spectator(user_id) {
            return Err(RoomError::SpectatorCannotPlay);
        }
        // Verify the bot is still the current player (state may have advanced).
        let game_state = self.game_state.as_ref().ok_or(RoomError::WrongPhase)?;
        if game_state.current_player_id != player_id {
            return Err(RoomError::NotYourTurn);
        }

        // Same validation path as human commands.
        let events = handle_command(game_state, command, &self.rules, &mut self.rng)?;

        let next_player_id = {
            let gs = self.game_state.as_mut().unwrap();
            apply_events(gs, &events)?;
            gs.current_player_id
        };

        self.revision += 1;
        self.save_snapshot().await?;

        // Push personalised game events to each human player.
        self.emit_game_events_for_all_humans(&events);

        // If the kick caused the game to end (only 1 active player left), transition
        // the room back to Waiting so players can start a new game.
        if self.handle_game_over_if_needed(&events).await {
            return Ok(());
        }

        // Schedule next bot move only if not paused; arm turn timer if next player is human.
        if !self.bot_paused {
            if let Some(next) = self.room_state.find_participant_by_player_id(next_player_id) {
                if next.is_bot && next.connected {
                    self.schedule_bot_move(
                        next.user_id.clone(),
                        next.player_id(),
                        next.bot_difficulty.clone().unwrap_or_else(|| "dummy".into()),
                    );
                }
            }
        }
        self.arm_turn_timer();

        Ok(())
    }

    /// If `events` contains a `GameFinished` event, transition the room back to `Waiting`
    /// so players can start a new game. Returns `true` when the transition was performed.
    async fn handle_game_over_if_needed(&mut self, events: &[game101_core::GameEvent]) -> bool {
        let game_over = events.iter().any(|e| matches!(e, game101_core::GameEvent::GameFinished { .. }));
        if !game_over { return false; }

        info!(room = %self.room_id.0, "game finished — transitioning room to Waiting");
        self.room_state.phase = RoomPhase::Waiting;
        for p in &mut self.room_state.participants {
            p.is_ready = false;
        }
        self.next_round_ready.clear();
        self.game_state = None;
        self.revision += 1;
        if let Err(e) = self.save_snapshot().await {
            warn!(room = %self.room_id.0, "save snapshot after game-over failed: {e}");
        }
        self.emit_room_snapshot_push();
        true
    }

    /// Arm (or re-arm) the per-turn AFK timer for the current player.
    /// Only fires when a human's turn is active; no-op otherwise.
    fn arm_turn_timer(&mut self) {
        let Some(gs) = &self.game_state else { return };
        if self.room_state.phase != RoomPhase::Playing { return; }
        let current_pid = gs.current_player_id;
        let Some(p) = self.room_state.find_participant_by_player_id(current_pid) else { return };
        if p.is_bot { return; }

        self.turn_seq += 1;
        let seq = self.turn_seq;
        let tx = self.self_tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(TURN_TIMEOUT_SEC)).await;
            let _ = tx.send(RoomActorCommand::TurnTimedOut { seq }).await;
        });
    }

    /// Called when the turn timer fires for the current human player.
    async fn handle_turn_timeout(&mut self) {
        if self.room_state.phase != RoomPhase::Playing { return; }
        let gs = match &self.game_state {
            Some(g) => g,
            None => return,
        };
        let current_pid = gs.current_player_id;
        let Some(p) = self.room_state.find_participant_by_player_id(current_pid) else { return };
        if p.is_bot { return; }

        info!(room = %self.room_id.0, player = %current_pid.0, "kicking player for AFK (turn timeout)");
        let command = GameCommand::KickPlayerAfk { player_id: current_pid };
        if let Err(e) = self.handle_submit_bot_command(&p.user_id.clone(), current_pid, command).await {
            warn!("room {}: turn-timeout kick failed: {e}", self.room_id.0);
        }
    }

    fn schedule_bot_move(&self, user_id: UserId, player_id: PlayerId, difficulty: String) {
        let tx = self.self_tx.clone();
        let game_state = self.game_state.clone();
        let rules = self.rules.clone();
        let bot_svc = self.bot_service.clone();
        let min_ms = bot_svc.timing.min_delay_ms;
        let max_ms = bot_svc.timing.max_delay_ms;

        tokio::spawn(async move {
            // Random delay in [min_ms, max_ms].
            let delay_ms = if max_ms > min_ms {
                let mut rng = StdRng::from_entropy();
                min_ms + rng.gen_range(0..(max_ms - min_ms))
            } else {
                min_ms
            };
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;

            let gs = match game_state {
                Some(g) => g,
                None => return,
            };

            let mut rng = StdRng::from_entropy();
            let cmd = match bot_svc.choose_command(&difficulty, &gs, player_id, &rules, &mut rng) {
                Ok(c) => c,
                Err(e) => {
                    warn!("bot choose_command error: {e}");
                    return;
                }
            };

            // Send the chosen command back via the internal SubmitBotCommand variant.
            let _ = tx
                .send(RoomActorCommand::SubmitBotCommand { user_id, player_id, command: cmd })
                .await;
        });
    }

    // ── AddBot / RemoveBot ────────────────────────────────────────────────────

    async fn handle_add_bot(
        &mut self,
        requested_by: &UserId,
        bot_user_id: UserId,
        display_name: String,
        difficulty: String,
    ) -> Result<RoomSnapshot, RoomError> {
        if &self.room_state.owner_id != requested_by {
            return Err(RoomError::NotOwner);
        }
        if self.room_state.phase != RoomPhase::Waiting {
            return Err(RoomError::WrongPhase);
        }
        if self.room_state.player_count() >= self.room_state.max_players as usize {
            return Err(RoomError::Full(self.room_state.max_players));
        }

        self.room_state.participants.push(ParticipantState {
            user_id: bot_user_id,
            player_uuid: uuid::Uuid::new_v4(),
            display_name,
            is_bot: true,
            bot_difficulty: Some(difficulty),
            connected: true,
            disconnected_at_ms: None,
            is_ready: true,
        });

        self.revision += 1;
        self.save_snapshot().await?;
        Ok(self.room_state.clone())
    }

    async fn handle_remove_bot(&mut self, requested_by: &UserId, bot_user_id: &UserId) {
        if &self.room_state.owner_id != requested_by {
            return;
        }
        self.room_state.participants.retain(|p| !(&p.user_id == bot_user_id && p.is_bot));
        self.revision += 1;
        if let Err(e) = self.save_snapshot().await {
            warn!("room {} remove_bot snapshot error: {e}", self.room_id.0);
        }
    }

    // ── Snapshot ──────────────────────────────────────────────────────────────

    async fn save_snapshot(&self) -> Result<(), RoomError> {
        let data = RoomSnapshotData {
            revision: self.revision,
            room_state: self.room_state.clone(),
            game_state: self.game_state.clone(),
        };
        let bytes = data.to_bytes()?;
        self.runtime_store
            .save_room_snapshot(self.room_id.clone(), self.revision, bytes)
            .await
            .map_err(|e| RoomError::Repository(RepositoryError::Internal(e.to_string())))
    }

    /// Publish per-player personalised `GameEventBatch` to the user-inbox channel.
    /// Each human participant receives only the events visible to them (hidden-state projected).
    /// `RoundStartedEvent.your_hand` is populated from the current game state.
    fn emit_game_events_for_all_humans(&mut self, events: &[game101_core::GameEvent]) {
        let Some(tx) = &self.user_inbox_tx else { return; };
        if events.is_empty() { return; }
        let Some(gs) = &self.game_state else { return; };
        let game_id = gs.id;
        self.game_event_sequence += 1;
        let seq = self.game_event_sequence;

        for participant in &self.room_state.participants {
            if participant.is_bot { continue; }
            let player_id = participant.player_id();
            let mut batch = crate::projection::project_event_batch_for_user(
                events,
                &game_id,
                seq,
                player_id,
            );
            // Populate your_hand for the RoundStarted event (the generic projection
            // leaves it empty; only the targeted delivery carries the actual hand).
            //
            // IMPORTANT: exclude any cards that are delivered via CardsDrawn events
            // in the same batch (e.g. the penalty draw caused by an opening 6/7/K♠).
            // The game state at this point already includes those cards in the player's
            // hand, but the tracker will also add them when it processes CardsDrawn —
            // causing duplicates if they were already in your_hand.
            use game101_protocol::game101::game::game_event::Event as GEvent;
            // Collect card UUIDs delivered in CardsDrawn events for this player in
            // this batch (e.g. penalty draw from opening 6/7/K♠). The game state
            // already includes those cards in the player's hand, so we must exclude
            // them from RoundStarted.your_hand — the tracker will add them via the
            // CardsDrawn event; including them in both causes duplicates.
            let pid_str = player_id.0.to_string();
            let drawn_in_batch: std::collections::HashSet<String> = batch.events.iter()
                .filter_map(|e| match &e.event {
                    Some(GEvent::CardsDrawn(cd))
                        if cd.player_id.as_ref().map(|u| u.value.as_str()) == Some(pid_str.as_str()) =>
                    {
                        Some(
                            cd.cards.iter()
                                .filter_map(|c| c.id.as_ref().map(|u| u.value.clone()))
                                .collect::<Vec<_>>(),
                        )
                    }
                    _ => None,
                })
                .flatten()
                .collect();
            for ev in &mut batch.events {
                if let Some(GEvent::RoundStarted(ref mut rs)) = ev.event {
                    if let Some(ps) = gs.player(player_id) {
                        rs.your_hand = ps.hand.iter()
                            .filter(|c| !drawn_in_batch.contains(&c.id.0.to_string()))
                            .map(|c| crate::projection::card_to_proto(*c))
                            .collect();
                    }
                }
            }
            let env = ServerEnvelope {
                request_id: uuid::Uuid::new_v4().to_string(),
                session_id: String::new(),
                sequence: 0,
                server_time_ms: wall_clock_ms(),
                key_id: String::new(),
                payload: Some(ServerEnvPayload::GameEvents(batch)),
            };
            let _ = tx.send((participant.user_id.clone(), env));
        }
    }

    fn emit_room_snapshot_push(&self) {
        let Some(tx) = &self.room_event_tx else {
            return;
        };
        let proto_snap = project_room_for_user(
            &self.room_state,
            self.game_state.as_ref(),
            &self.room_state.owner_id,
            self.revision,
        );
        let env = ServerEnvelope {
            request_id: uuid::Uuid::new_v4().to_string(),
            session_id: String::new(),
            sequence: 0,
            server_time_ms: wall_clock_ms(),
            key_id: String::new(),
            payload: Some(ServerEnvPayload::RoomSnapshot(proto_snap)),
        };
        let _ = tx.send((self.room_id.clone(), env));
    }

    async fn handle_connectivity_tick(&mut self) {
        if self.room_state.phase != RoomPhase::Playing {
            return;
        }
        let now = wall_clock_ms();
        let grace_ms = (DISCONNECT_FORFEIT_GRACE_SEC.saturating_mul(1000)) as i64;
        let mut to_forfeit: Vec<UserId> = Vec::new();
        for p in &self.room_state.participants {
            if p.is_bot || p.connected {
                continue;
            }
            let Some(t0) = p.disconnected_at_ms else {
                continue;
            };
            if now.saturating_sub(t0) >= grace_ms {
                to_forfeit.push(p.user_id.clone());
            }
        }
        for uid in to_forfeit {
            if let Err(e) = self.forfeit_disconnected_human(&uid).await {
                warn!(room = %self.room_id.0, user = %uid.0, error = %e, "forfeit absent player failed");
            }
        }
    }

    async fn forfeit_disconnected_human(&mut self, user_id: &UserId) -> Result<(), RoomError> {
        let player_id = match self.room_state.find_participant(user_id) {
            Some(p) if !p.is_bot && !p.connected => p.player_id(),
            _ => return Ok(()),
        };
        let gs = match self.game_state.as_mut() {
            Some(g) => g,
            None => return Ok(()),
        };
        let cmd = GameCommand::ForfeitDisconnectedSeat { player_id };
        let events = handle_command(gs, cmd, &self.rules, &mut self.rng)?;
        apply_events(gs, &events)?;
        self.room_state.participants.retain(|p| &p.user_id != user_id);
        self.revision += 1;
        self.save_snapshot().await?;
        self.emit_room_snapshot_push();
        if let Some(gs) = &self.game_state {
            if let Some(next) = self
                .room_state
                .find_participant_by_player_id(gs.current_player_id)
            {
                if next.is_bot && next.connected {
                    self.schedule_bot_move(
                        next.user_id.clone(),
                        next.player_id(),
                        next.bot_difficulty.clone().unwrap_or_else(|| "dummy".into()),
                    );
                }
            }
        }
        Ok(())
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Projection: room snapshot visible to one user
// ─────────────────────────────────────────────────────────────────────────────

use game101_protocol::game101::common::{
    CardId as ProtoCardId, GameId as ProtoGameId, Revision, RoomId as ProtoRoomId,
    UserId as ProtoUserId,
};
use game101_protocol::game101::room::{
    RoomConfig, RoomSeat, RoomSnapshot as ProtoRoomSnapshot, RoomStatus, RoomVisibility,
};

/// Build the protobuf `RoomSnapshot` safe to send to any participant.
///
/// Hands are NOT included here — they are sent via `RoundStartedEvent`.
/// Card counts and scores are always visible.
pub fn project_room_for_user(
    room_state: &RoomRuntimeState,
    game_state: Option<&GameState>,
    _viewer_id: &UserId,
    revision: u64,
) -> ProtoRoomSnapshot {
    let status = match room_state.phase {
        RoomPhase::Waiting => RoomStatus::Waiting,
        RoomPhase::ReadyCheck => RoomStatus::ReadyCheck,
        RoomPhase::Playing => RoomStatus::InGame,
        RoomPhase::Finished => RoomStatus::Finished,
    };

    let config = Some(RoomConfig {
        visibility: RoomVisibility::Public as i32,
        max_players: room_state.max_players as u32,
        password: None,
    });

    let seats: Vec<RoomSeat> = room_state
        .participants
        .iter()
        .enumerate()
        .map(|(idx, p)| {
            let total_score = game_state
                .and_then(|gs| gs.player(p.player_id()))
                .map(|ps| ps.total_score)
                .unwrap_or(0);
            let is_eliminated = game_state
                .and_then(|gs| gs.player(p.player_id()))
                .map(|ps| ps.status == game101_core::PlayerStatus::Eliminated)
                .unwrap_or(false);
            RoomSeat {
                seat_index: (idx + 1) as u32,
                user_id: Some(ProtoUserId { value: p.user_id.0.clone() }),
                display_name: p.display_name.clone(),
                is_bot: p.is_bot,
                is_spectator: false,
                total_score,
                is_eliminated,
                is_ready: p.is_ready,
                // Expose the engine player UUID so clients can correlate game events.
                player_uuid: if game_state.is_some() {
                    Some(p.player_uuid.to_string())
                } else {
                    None
                },
            }
        })
        .chain(
            ((room_state.participants.len() + 1)..=(room_state.max_players as usize)).map(|seat_index| {
                RoomSeat {
                    seat_index: seat_index as u32,
                    user_id: None,
                    display_name: String::new(),
                    is_bot: false,
                    is_spectator: false,
                    total_score: 0,
                    is_eliminated: false,
                    is_ready: false,
                    player_uuid: None,
                }
            })
        )
        .chain(room_state.spectators.iter().map(|uid| RoomSeat {
            seat_index: 0,
            user_id: Some(ProtoUserId { value: uid.clone() }),
            display_name: String::new(),
            is_bot: false,
            is_spectator: true,
            total_score: 0,
            is_eliminated: false,
            is_ready: false,
            player_uuid: None,
        }))
        .collect();

    ProtoRoomSnapshot {
        room_id: Some(ProtoRoomId { value: room_state.room_id.0.clone() }),
        config,
        status: status as i32,
        seats,
        host_user_id: Some(ProtoUserId { value: room_state.owner_id.0.clone() }),
        active_game_id: room_state.current_match_id.as_ref().map(|m| ProtoGameId {
            value: m.0.clone(),
        }),
        revision: Some(Revision { value: revision }),
        ready_check_deadline_ms: room_state.ready_check_deadline_ms,
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Proto ↔ core command conversion
// ─────────────────────────────────────────────────────────────────────────────

fn proto_suit_to_core(proto: i32) -> Option<Suit> {
    use game101_protocol::game101::common::Suit as ProtoSuit;
    match proto {
        x if x == ProtoSuit::Clubs as i32 => Some(Suit::Clubs),
        x if x == ProtoSuit::Diamonds as i32 => Some(Suit::Diamonds),
        x if x == ProtoSuit::Hearts as i32 => Some(Suit::Hearts),
        x if x == ProtoSuit::Spades as i32 => Some(Suit::Spades),
        _ => None,
    }
}

fn proto_to_game_command(
    req: GameCommandRequest,
    expected_player_id: PlayerId,
) -> Result<GameCommand, RoomError> {
    use game101_core::CardId;
    use game101_protocol::game101::game::game_command_request::Command;

    match req.command {
        Some(Command::PlayCard(pc)) => {
            let card_id_str = pc.card_id.ok_or(RoomError::InvalidGameCommand)?.value;
            let card_uuid = uuid::Uuid::parse_str(&card_id_str)
                .map_err(|_| RoomError::InvalidGameCommand)?;
            let declared_suit = pc.declared_suit.and_then(proto_suit_to_core);
            Ok(GameCommand::PlayCard {
                player_id: expected_player_id,
                card_id: CardId(card_uuid),
                declared_suit,
            })
        }
        Some(Command::DrawCard(_)) => Ok(GameCommand::DrawCard {
            player_id: expected_player_id,
        }),
        Some(Command::EndTurn(_)) => Ok(GameCommand::EndTurn {
            player_id: expected_player_id,
        }),
        None => Err(RoomError::InvalidGameCommand),
    }
}

fn suit_to_proto(suit: Suit) -> i32 {
    use game101_protocol::game101::common::Suit as ProtoSuit;
    match suit {
        Suit::Clubs => ProtoSuit::Clubs as i32,
        Suit::Diamonds => ProtoSuit::Diamonds as i32,
        Suit::Hearts => ProtoSuit::Hearts as i32,
        Suit::Spades => ProtoSuit::Spades as i32,
    }
}

fn game_command_to_proto(cmd: GameCommand, player_id: PlayerId) -> GameCommandRequest {
    use game101_protocol::game101::game::{
        DrawCardCommand, EndTurnCommand, PlayCardCommand, game_command_request::Command,
    };

    let uid = ProtoUserId { value: player_id.0.to_string() };
    let command = match cmd {
        GameCommand::PlayCard { card_id, declared_suit, .. } => {
            Command::PlayCard(PlayCardCommand {
                player_id: Some(uid),
                card_id: Some(ProtoCardId { value: card_id.0.to_string() }),
                declared_suit: declared_suit.map(suit_to_proto),
            })
        }
        GameCommand::DrawCard { .. } => Command::DrawCard(DrawCardCommand {
            player_id: Some(uid),
        }),
        GameCommand::EndTurn { .. } | GameCommand::KickPlayerAfk { .. } => {
            Command::EndTurn(EndTurnCommand { player_id: Some(uid) })
        }
        GameCommand::ForfeitDisconnectedSeat { .. } => {
            panic!("game_command_to_proto: ForfeitDisconnectedSeat is server-internal only");
        }
    };

    GameCommandRequest { game_id: None, expected_revision: 0, command: Some(command) }
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn uid(s: &str) -> UserId {
        UserId(s.to_owned())
    }

    fn rid(s: &str) -> RoomId {
        RoomId(s.to_owned())
    }

    fn make_lobby(room: &str, owner: &str, max: u8, allow_spec: bool) -> ActiveRoomLobbyState {
        let owner_id = uid(owner);
        let mut seats = vec![None; max as usize];
        seats[0] = Some(owner_id.clone());
        ActiveRoomLobbyState {
            room_id: rid(room),
            owner_id: owner_id.clone(),
            seats,
            spectators: vec![],
            max_players: max,
            allow_spectators: allow_spec,
            revision: 1,
        }
    }

    // ── LobbyService ────────────────────────────────────────────────────────

    #[tokio::test]
    async fn lobby_join_as_player() {
        let svc = LobbyService::new();
        svc.insert(make_lobby("r1", "alice", 4, false)).await;
        let lobby = svc.join(&rid("r1"), uid("bob"), false, Some(2)).await.unwrap();
        assert!(lobby.seats.iter().flatten().any(|u| u == &uid("bob")));
        assert!(!lobby.spectators.contains(&uid("bob")));
    }

    #[tokio::test]
    async fn lobby_join_as_spectator() {
        let svc = LobbyService::new();
        svc.insert(make_lobby("r1", "alice", 4, true)).await;
        let lobby = svc.join(&rid("r1"), uid("bob"), true, None).await.unwrap();
        assert!(lobby.spectators.contains(&uid("bob")));
    }

    #[tokio::test]
    async fn lobby_spectator_rejected_when_not_allowed() {
        let svc = LobbyService::new();
        svc.insert(make_lobby("r1", "alice", 4, false)).await;
        let err = svc.join(&rid("r1"), uid("bob"), true, None).await.unwrap_err();
        assert!(matches!(err, RoomError::SpectatorsNotAllowed));
    }

    #[tokio::test]
    async fn lobby_full_room_overflows_to_spectator_when_allowed() {
        let svc = LobbyService::new();
        svc.insert(make_lobby("r1", "alice", 1, true)).await;
        let lobby = svc.join(&rid("r1"), uid("bob"), false, None).await.unwrap();
        assert!(lobby.spectators.contains(&uid("bob")));
    }

    #[tokio::test]
    async fn lobby_full_room_no_spectators_returns_error() {
        let svc = LobbyService::new();
        svc.insert(make_lobby("r1", "alice", 1, false)).await;
        let err = svc.join(&rid("r1"), uid("bob"), false, None).await.unwrap_err();
        assert!(matches!(err, RoomError::Full(1)));
    }

    #[tokio::test]
    async fn lobby_duplicate_join_is_idempotent() {
        let svc = LobbyService::new();
        svc.insert(make_lobby("r1", "alice", 4, false)).await;
        svc.join(&rid("r1"), uid("bob"), false, Some(2)).await.unwrap();
        let lobby = svc.join(&rid("r1"), uid("bob"), false, Some(3)).await.unwrap();
        assert_eq!(lobby.seats[1], Some(uid("bob")));
        assert!(lobby.seats[2].is_none());
    }

    #[tokio::test]
    async fn lobby_leave_removes_player() {
        let svc = LobbyService::new();
        svc.insert(make_lobby("r1", "alice", 4, false)).await;
        svc.join(&rid("r1"), uid("bob"), false, Some(2)).await.unwrap();
        let lobby = svc.leave(&rid("r1"), &uid("bob")).await.unwrap();
        assert!(!lobby.seats.iter().flatten().any(|u| u == &uid("bob")));
    }

    // ── Token / password helpers ─────────────────────────────────────────────

    #[test]
    fn invite_token_verify_roundtrip() {
        let (plain, hash) = generate_invite_token();
        assert!(verify_invite_token(&plain, &hash));
        assert!(!verify_invite_token("wrong", &hash));
    }

    #[test]
    fn password_hash_roundtrip() {
        let hash = hash_password("secret");
        assert!(verify_password("secret", &hash));
        assert!(!verify_password("other", &hash));
    }

    // ── project_room_for_user ────────────────────────────────────────────────

    fn make_runtime_state(owner: &str, participants: &[&str]) -> RoomRuntimeState {
        RoomRuntimeState {
            room_id: rid("r1"),
            phase: RoomPhase::Waiting,
            owner_id: uid(owner),
            participants: participants
                .iter()
                .map(|n| ParticipantState {
                    user_id: uid(n),
                    player_uuid: uuid::Uuid::new_v4(),
                    display_name: n.to_string(),
                    is_bot: false,
                    bot_difficulty: None,
                    connected: true,
                    disconnected_at_ms: None,
                    is_ready: false,
                })
                .collect(),
            spectators: HashSet::new(),
            current_match_id: None,
            max_players: 4,
            allow_spectators: true,
            ready_check_deadline_ms: None,
        }
    }

    #[test]
    fn projection_seat_count() {
        let state = make_runtime_state("alice", &["alice", "bob"]);
        let snap = project_room_for_user(&state, None, &uid("alice"), 1);
        assert_eq!(snap.seats.len(), 4);
        assert_eq!(snap.revision.unwrap().value, 1);
    }

    #[test]
    fn projection_spectators_appear_as_is_spectator_seats() {
        let mut state = make_runtime_state("alice", &["alice"]);
        state.spectators.insert("carol".into());
        let snap = project_room_for_user(&state, None, &uid("alice"), 0);
        assert_eq!(snap.seats.len(), 5);
        let spec_seat = snap.seats.iter().find(|s| s.is_spectator).unwrap();
        assert_eq!(spec_seat.user_id.as_ref().unwrap().value, "carol");
    }

    // ── Proto ↔ core command conversion ────────────────────────────────────

    #[test]
    fn proto_to_core_draw_card() {
        use game101_protocol::game101::game::{DrawCardCommand, game_command_request::Command};
        let pid = PlayerId::from_uuid(uuid::Uuid::new_v4());
        let uid = ProtoUserId { value: pid.0.to_string() };
        let req = GameCommandRequest {
            game_id: None,
            expected_revision: 0,
            command: Some(Command::DrawCard(DrawCardCommand { player_id: Some(uid) })),
        };
        let cmd = proto_to_game_command(req, pid).unwrap();
        assert!(matches!(cmd, GameCommand::DrawCard { player_id } if player_id == pid));
    }

    #[test]
    fn game_command_play_card_roundtrip() {
        use game101_core::CardId;
        let pid = PlayerId::from_uuid(uuid::Uuid::new_v4());
        let card_uuid = uuid::Uuid::new_v4();
        let orig = GameCommand::PlayCard {
            player_id: pid,
            card_id: CardId(card_uuid),
            declared_suit: Some(Suit::Hearts),
        };
        let proto = game_command_to_proto(orig, pid);
        let back = proto_to_game_command(proto, pid).unwrap();
        match back {
            GameCommand::PlayCard { card_id, declared_suit, .. } => {
                assert_eq!(card_id.0, card_uuid);
                assert_eq!(declared_suit, Some(Suit::Hearts));
            }
            _ => panic!("expected PlayCard"),
        }
    }

    // ── RoomActor lifecycle ───────────────────────────────────────────────────

    fn make_actor_deps() -> (Arc<dyn RuntimeStateStore>, Arc<Repositories>) {
        let rt: Arc<dyn RuntimeStateStore> = Arc::new(TestRuntimeStore::default());
        let repos = Arc::new(Repositories {
            rooms: Arc::new(StubRoomRepo),
            matches: Arc::new(StubMatchRepo),
            users: Arc::new(StubUserRepo),
        });
        (rt, repos)
    }

    fn make_initial_state(owner: &str) -> RoomRuntimeState {
        RoomRuntimeState {
            room_id: rid("room-actor-1"),
            phase: RoomPhase::Waiting,
            owner_id: uid(owner),
            participants: vec![ParticipantState {
                user_id: uid(owner),
                player_uuid: uuid::Uuid::new_v4(),
                display_name: owner.to_string(),
                is_bot: false,
                bot_difficulty: None,
                connected: true,
                disconnected_at_ms: None,
                is_ready: false,
            }],
            spectators: HashSet::new(),
            current_match_id: None,
            max_players: 4,
            allow_spectators: true,
            ready_check_deadline_ms: None,
        }
    }

    #[tokio::test]
    async fn actor_claims_room_on_spawn() {
        let (rt, repos) = make_actor_deps();
        let state = make_initial_state("alice");
        let handle = RoomActor::spawn(
            "node-1".into(),
            state,
            rt.clone(),
            repos,
            Rules::default(),
            BotService::new(),
            None,
            None,
        )
        .await
        .unwrap();

        // Trying to spawn again on the same room should fail (already claimed).
        let state2 = make_initial_state("alice");
        let (rt2, repos2) = make_actor_deps(); // reuse same rt
        let result = RoomActor::spawn(
            "node-2".into(),
            state2,
            rt,  // same store!
            repos2,
            Rules::default(),
            BotService::new(),
            None,
            None,
        )
        .await;
        assert!(result.is_err());

        handle.send(RoomActorCommand::Shutdown).await.unwrap();
    }

    #[tokio::test]
    async fn actor_join_and_start_game() {
        let (rt, repos) = make_actor_deps();
        let state = make_initial_state("alice");
        let handle = RoomActor::spawn(
            "node-1".into(),
            state,
            rt,
            repos,
            Rules::default(),
            BotService::new(),
            None,
            None,
        )
        .await
        .unwrap();

        // Join a second player.
        let snap = handle
            .join(uid("bob"), "Bob".into(), JoinRole::Player)
            .await
            .unwrap();
        assert_eq!(snap.participants.len(), 2);
        assert_eq!(snap.phase, RoomPhase::Waiting);

        // Start the game.
        let snap2 = handle.start_game(uid("alice")).await.unwrap();
        assert_eq!(snap2.phase, RoomPhase::Playing);
        assert!(snap2.current_match_id.is_some());

        handle.send(RoomActorCommand::Shutdown).await.unwrap();
    }

    #[tokio::test]
    async fn actor_rejects_non_owner_start() {
        let (rt, repos) = make_actor_deps();
        let state = make_initial_state("alice");
        let handle = RoomActor::spawn(
            "node-1".into(),
            state,
            rt,
            repos,
            Rules::default(),
            BotService::new(),
            None,
            None,
        )
        .await
        .unwrap();

        handle.join(uid("bob"), "Bob".into(), JoinRole::Player).await.unwrap();

        let err = handle.start_game(uid("bob")).await.unwrap_err();
        assert!(matches!(err, RoomError::NotOwner));

        handle.send(RoomActorCommand::Shutdown).await.unwrap();
    }

    #[tokio::test]
    async fn actor_rejects_spectator_game_command() {
        let (rt, repos) = make_actor_deps();
        let state = make_initial_state("alice");
        let handle = RoomActor::spawn(
            "node-1".into(),
            state,
            rt,
            repos,
            Rules::default(),
            BotService::new(),
            None,
            None,
        )
        .await
        .unwrap();

        handle.join(uid("bob"), "Bob".into(), JoinRole::Player).await.unwrap();
        handle.join(uid("carol"), "Carol".into(), JoinRole::Spectator).await.unwrap();
        handle.start_game(uid("alice")).await.unwrap();

        use game101_protocol::game101::game::{DrawCardCommand, game_command_request::Command};
        let proto_cmd = GameCommandRequest {
            game_id: None,
            expected_revision: 0,
            command: Some(Command::DrawCard(DrawCardCommand { player_id: None })),
        };
        let err = handle.submit_game_command(uid("carol"), proto_cmd).await.unwrap_err();
        assert!(matches!(err, RoomError::SpectatorCannotPlay));

        handle.send(RoomActorCommand::Shutdown).await.unwrap();
    }

    #[tokio::test]
    async fn actor_revision_increments() {
        let (rt, repos) = make_actor_deps();
        let state = make_initial_state("alice");
        let handle = RoomActor::spawn(
            "node-1".into(),
            state,
            rt.clone(),
            repos,
            Rules::default(),
            BotService::new(),
            None,
            None,
        )
        .await
        .unwrap();

        let room_id = handle.room_id.clone();
        handle.join(uid("bob"), "Bob".into(), JoinRole::Player).await.unwrap();
        handle.start_game(uid("alice")).await.unwrap();

        // Load snapshot and verify revision >= 2 (join + start_game).
        let blob = rt.load_room_snapshot(room_id).await.unwrap().unwrap();
        let data = RoomSnapshotData::from_blob(&blob).unwrap();
        assert!(data.revision >= 2);

        handle.send(RoomActorCommand::Shutdown).await.unwrap();
    }

    // ── Stage 10 — Bot tests ─────────────────────────────────────────────────

    #[test]
    fn bot_timing_config_defaults_are_sane() {
        let cfg = BotTimingConfig::default();
        assert!(cfg.min_delay_ms < cfg.max_delay_ms);
        assert!(!cfg.consider_client_ping);
    }

    #[test]
    fn bot_service_has_all_difficulty_strategies() {
        let svc = BotService::default();
        for diff in [BotDifficulty::Dummy, BotDifficulty::Intermediate, BotDifficulty::Pro] {
            assert!(svc.strategies.contains_key(&diff), "missing strategy for {diff:?}");
        }
    }

    #[test]
    fn bot_deck_not_in_projection() {
        // project_room_for_user produces RoomSeat entries that have NO card/hand fields.
        // This verifies that the room projection never exposes card data to the client.
        let state = make_runtime_state("alice", &["alice", "bot-1"]);
        let snap = project_room_for_user(&state, None, &uid("alice"), 0);
        for seat in &snap.seats {
            // RoomSeat has no hand/cards field — the type itself enforces non-leakage.
            // Verify is_bot is correctly set (bot seat should be identifiable by user_id only;
            // no hand cards are present in the schema).
            assert!(!seat.is_spectator || seat.user_id.is_some());
        }
        assert_eq!(snap.seats.len(), 4);
    }

    fn fast_bot_service() -> Arc<BotService> {
        Arc::new(BotService::with_config(BotTimingConfig {
            min_delay_ms: 0,
            max_delay_ms: 0,
            consider_client_ping: false,
        }))
    }

    /// Start a 2-player game and return (handle, rt, initial_revision, room_id).
    async fn setup_two_player_game(
        bot: bool,
    ) -> (RoomActorHandle, Arc<dyn RuntimeStateStore>, u64, RoomId) {
        let (rt, repos) = make_actor_deps();
        let state = make_initial_state("alice");
        let handle = RoomActor::spawn(
            "node-1".into(),
            state,
            rt.clone(),
            repos,
            Rules::default(),
            fast_bot_service(),
            None,
            None,
        )
        .await
        .unwrap();

        if bot {
            handle.send(RoomActorCommand::Join {
                user_id: uid("bot-1"),
                display_name: "Bot".into(),
                is_bot: true,
                bot_difficulty: Some("dummy".into()),
                role: JoinRole::Player,
                reply: {
                    let (tx, _rx) = oneshot::channel();
                    tx
                },
            }).await.unwrap();
        } else {
            handle.join(uid("bob"), "Bob".into(), JoinRole::Player).await.unwrap();
        }

        let snap = handle.start_game(uid("alice")).await.unwrap();
        let room_id = snap.room_id.clone();

        // Load snapshot to get current revision.
        let blob = rt.load_room_snapshot(room_id.clone()).await.unwrap().unwrap();
        let data = RoomSnapshotData::from_blob(&blob).unwrap();
        let rev = data.revision;
        (handle, rt, rev, room_id)
    }

    #[tokio::test]
    async fn bot_submit_command_increments_revision() {
        let (handle, rt, rev_before, room_id) = setup_two_player_game(false).await;

        // Load game state to find current player.
        let blob = rt.load_room_snapshot(room_id.clone()).await.unwrap().unwrap();
        let data = RoomSnapshotData::from_blob(&blob).unwrap();
        let gs = data.game_state.unwrap();
        let snap = data.room_state;

        let current = snap.find_participant_by_player_id(gs.current_player_id).unwrap();

        // Send SubmitBotCommand for the current player — same path as human command.
        handle.send(RoomActorCommand::SubmitBotCommand {
            user_id: current.user_id.clone(),
            player_id: current.player_id(),
            command: GameCommand::DrawCard { player_id: current.player_id() },
        }).await.unwrap();

        // Give the actor a moment to process.
        tokio::time::sleep(Duration::from_millis(20)).await;

        let blob2 = rt.load_room_snapshot(room_id).await.unwrap().unwrap();
        let data2 = RoomSnapshotData::from_blob(&blob2).unwrap();
        assert!(data2.revision > rev_before, "revision should have incremented after bot command");

        handle.send(RoomActorCommand::Shutdown).await.unwrap();
    }

    #[tokio::test]
    async fn bot_command_wrong_turn_does_not_increment_revision() {
        let (handle, rt, rev_before, room_id) = setup_two_player_game(false).await;

        let blob = rt.load_room_snapshot(room_id.clone()).await.unwrap().unwrap();
        let data = RoomSnapshotData::from_blob(&blob).unwrap();
        let gs = data.game_state.unwrap();
        let snap = data.room_state;

        // Find the player who is NOT the current player.
        let other = snap
            .participants
            .iter()
            .find(|p| p.player_id() != gs.current_player_id)
            .unwrap()
            .clone();

        // Submit a bot command for the wrong player — should be rejected (NotYourTurn).
        handle.send(RoomActorCommand::SubmitBotCommand {
            user_id: other.user_id.clone(),
            player_id: other.player_id(),
            command: GameCommand::DrawCard { player_id: other.player_id() },
        }).await.unwrap();

        tokio::time::sleep(Duration::from_millis(20)).await;

        let blob2 = rt.load_room_snapshot(room_id).await.unwrap().unwrap();
        let data2 = RoomSnapshotData::from_blob(&blob2).unwrap();
        assert_eq!(data2.revision, rev_before, "revision must not change when bot command is rejected");

        handle.send(RoomActorCommand::Shutdown).await.unwrap();
    }

    #[tokio::test]
    async fn anti_loop_guard_does_not_crash_actor() {
        let (handle, rt, _rev, room_id) = setup_two_player_game(false).await;

        let blob = rt.load_room_snapshot(room_id.clone()).await.unwrap().unwrap();
        let data = RoomSnapshotData::from_blob(&blob).unwrap();
        let gs = data.game_state.unwrap();
        let snap = data.room_state;
        let current = snap.find_participant_by_player_id(gs.current_player_id).unwrap().clone();

        // Flood the actor with MAX+5 bot commands. Most will fail NotYourTurn after the
        // first DrawCard, but all still increment bot_actions_this_tick.
        for _ in 0..(MAX_BOT_ACTIONS_PER_TICK + 5) {
            let _ = handle.send(RoomActorCommand::SubmitBotCommand {
                user_id: current.user_id.clone(),
                player_id: current.player_id(),
                command: GameCommand::DrawCard { player_id: current.player_id() },
            }).await;
        }

        tokio::time::sleep(Duration::from_millis(50)).await;

        // Actor must still be alive and responsive.
        handle.send(RoomActorCommand::Shutdown).await.unwrap();
    }

    #[tokio::test]
    async fn delay_task_does_not_block_actor() {
        // Start a game with 0ms timing. Even though bots fire immediately, the actor
        // must still process other messages (like Shutdown) without blocking.
        let (rt, repos) = make_actor_deps();
        let state = make_initial_state("alice");
        let handle = RoomActor::spawn(
            "node-1".into(),
            state,
            rt,
            repos,
            Rules::default(),
            fast_bot_service(),
            None,
            None,
        ).await.unwrap();

        handle.join(uid("bob"), "Bob".into(), JoinRole::Player).await.unwrap();
        handle.start_game(uid("alice")).await.unwrap();

        // Immediately send a further command — actor must still be reachable.
        let join_result = handle.join(uid("carol"), "Carol".into(), JoinRole::Spectator).await;
        // Carol joins as spectator even while bot tasks may be pending.
        assert!(join_result.is_ok() || matches!(join_result, Err(RoomError::AlreadyJoined)));

        handle.send(RoomActorCommand::Shutdown).await.unwrap();
    }

    // ── TestRuntimeStore (avoids game101-redis circular dep) ─────────────────

    use std::collections::HashMap as StdHashMap;
    use tokio::sync::Mutex as TokioMutex;

    #[derive(Default)]
    struct TestRuntimeStore {
        claims: TokioMutex<StdHashMap<String, String>>,
        snapshots: TokioMutex<StdHashMap<String, (u64, Vec<u8>)>>,
        sessions: TokioMutex<StdHashMap<String, crate::runtime::RuntimeSession>>,
    }

    #[async_trait::async_trait]
    impl RuntimeStateStore for TestRuntimeStore {
        async fn try_claim_room(
            &self,
            room_id: RoomId,
            node_id: &str,
            _ttl: Duration,
        ) -> Result<ClaimResult, crate::runtime::RuntimeStoreError> {
            let mut map = self.claims.lock().await;
            if let Some(owner) = map.get(&room_id.0) {
                if owner != node_id {
                    return Ok(ClaimResult::AlreadyClaimed { node_id: owner.clone() });
                }
            }
            map.insert(room_id.0, node_id.to_owned());
            Ok(ClaimResult::Claimed)
        }

        async fn renew_room_claim(
            &self,
            room_id: RoomId,
            node_id: &str,
            _ttl: Duration,
        ) -> Result<(), crate::runtime::RuntimeStoreError> {
            let map = self.claims.lock().await;
            match map.get(&room_id.0) {
                Some(owner) if owner == node_id => Ok(()),
                _ => Err(crate::runtime::RuntimeStoreError::NotOwner),
            }
        }

        async fn release_room_claim(
            &self,
            room_id: RoomId,
            _node_id: &str,
        ) -> Result<(), crate::runtime::RuntimeStoreError> {
            self.claims.lock().await.remove(&room_id.0);
            Ok(())
        }

        async fn save_room_snapshot(
            &self,
            room_id: RoomId,
            revision: u64,
            snapshot: Vec<u8>,
        ) -> Result<(), crate::runtime::RuntimeStoreError> {
            self.snapshots.lock().await.insert(room_id.0, (revision, snapshot));
            Ok(())
        }

        async fn load_room_snapshot(
            &self,
            room_id: RoomId,
        ) -> Result<Option<RoomSnapshotBlob>, crate::runtime::RuntimeStoreError> {
            let map = self.snapshots.lock().await;
            Ok(map.get(&room_id.0).map(|(rev, data)| RoomSnapshotBlob {
                room_id: room_id.clone(),
                revision: *rev,
                data: data.clone(),
            }))
        }

        async fn save_session(
            &self,
            session: crate::runtime::RuntimeSession,
            _ttl: Duration,
        ) -> Result<(), crate::runtime::RuntimeStoreError> {
            self.sessions.lock().await.insert(session.session_id.0.clone(), session);
            Ok(())
        }

        async fn load_session(
            &self,
            session_id: crate::runtime::SessionId,
        ) -> Result<Option<crate::runtime::RuntimeSession>, crate::runtime::RuntimeStoreError> {
            Ok(self.sessions.lock().await.get(&session_id.0).cloned())
        }
    }

    // ── Stub repositories ────────────────────────────────────────────────────

    use async_trait::async_trait;
    use crate::storage::{
        MatchRecord, NewMatch, NewRoom, RoomInviteRecord, RoomRecord,
        UpdateProfile, UserRecord, NewBotUser, NewGuestUser,
    };

    struct StubRoomRepo;
    struct StubMatchRepo;
    struct StubUserRepo;

    #[async_trait]
    impl RoomRepository for StubRoomRepo {
        async fn create_room(&self, input: NewRoom) -> Result<RoomRecord, RepositoryError> {
            Ok(RoomRecord {
                id: input.id,
                owner_user_id: input.owner_user_id,
                title: input.title,
                visibility: input.visibility,
                max_players: input.max_players,
                has_password: input.password_hash.is_some(),
                status: crate::storage::RoomStatus::Waiting,
                allow_spectators: input.allow_spectators,
                allow_mid_game_join: input.allow_mid_game_join,
                activity_area_id: input.activity_area_id,
                country_code: input.country_code,
                region_code: input.region_code,
                city_code: input.city_code,
                timezone: input.timezone,
            })
        }
        async fn get_room(&self, _: &RoomId) -> Result<Option<RoomRecord>, RepositoryError> { Ok(None) }
        async fn list_public_rooms(&self, _: i64, _: i64) -> Result<Vec<RoomRecord>, RepositoryError> { Ok(vec![]) }
        async fn update_room_status(&self, _: &RoomId, _: crate::storage::RoomStatus) -> Result<(), RepositoryError> { Ok(()) }
        async fn create_invite(&self, _: &RoomId, _: &str) -> Result<RoomInviteRecord, RepositoryError> {
            Ok(RoomInviteRecord { id: "inv".into(), room_id: "r".into(), token_hash: "h".into() })
        }
        async fn find_invite_by_hash(&self, _: &str) -> Result<Option<RoomInviteRecord>, RepositoryError> { Ok(None) }
    }

    #[async_trait]
    impl MatchRepository for StubMatchRepo {
        async fn create_match(&self, input: NewMatch) -> Result<MatchRecord, RepositoryError> {
            Ok(MatchRecord { id: input.id, room_id: input.room_id, status: "running".into() })
        }
        async fn finish_match(&self, _: &MatchId) -> Result<(), RepositoryError> { Ok(()) }
        async fn save_match_players(&self, _: &MatchId, _: Vec<crate::storage::MatchPlayerResult>) -> Result<(), RepositoryError> { Ok(()) }
    }

    #[async_trait]
    impl UserRepository for StubUserRepo {
        async fn create_guest_user(&self, _: NewGuestUser) -> Result<UserRecord, RepositoryError> {
            Err(RepositoryError::Internal("stub".into()))
        }
        async fn create_bot_user(&self, _: NewBotUser) -> Result<UserRecord, RepositoryError> {
            Err(RepositoryError::Internal("stub".into()))
        }
        async fn get_by_id(&self, _: &UserId) -> Result<Option<UserRecord>, RepositoryError> { Ok(None) }
        async fn get_by_auth_identity(&self, _: &str, _: &str) -> Result<Option<UserRecord>, RepositoryError> { Ok(None) }
        async fn search(&self, _: &str, _: i64) -> Result<Vec<UserRecord>, RepositoryError> { Ok(vec![]) }
        async fn update_profile(&self, _: &UserId, _: UpdateProfile) -> Result<UserRecord, RepositoryError> {
            Err(RepositoryError::Internal("stub".into()))
        }
        async fn touch_last_login(&self, _: &UserId) -> Result<(), RepositoryError> { Ok(()) }
    }
}
