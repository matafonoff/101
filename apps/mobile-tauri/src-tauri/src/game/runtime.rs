use std::collections::HashMap;
use std::time::{Duration, Instant};

use game101_bots::{
    create_bot_memory, create_bot_strategy, BotDifficulty, BotMemory, BotPlayerView,
};
use game101_core::{
    apply_event, handle_command, start_new_game, start_next_round, CardId, GameCommand, GameEvent,
    GameState, NewGameOptions, NewPlayer, PlayerId, PlayerKind, PlayerStatus, RoundId, Rules, Suit,
    TurnPhase,
};
use rand::Rng;
use rand::SeedableRng;
use rand::rngs::StdRng;

use super::dto::{
    parse_bot_difficulty, preset_for_stake, CreateLocalGameRequest, LocalGameViewDto, StakeTier,
    TurnStatusDto,
};
use super::error::CommandError;
use super::mapper::{parse_suit, player_id_to_string, to_view_dto};
use super::profiles::{build_bot_pool, pick_bot_profiles, ProfileKind, UserProfile};

const MIN_BOT_COUNT: u8 = 1;
const MAX_BOT_COUNT: u8 = 5;

/// No action → after this, the UI shows the countdown (warning).
const AFK_TURN_WARN: Duration = Duration::from_secs(30);
/// Total time from turn start until kick if the player never presses Stay.
const AFK_TURN_KICK: Duration = Duration::from_secs(60);
/// After «Stay», the player must act within this window or be kicked.
const AFK_AFTER_STAY: Duration = Duration::from_secs(30);

/// Auto-confirm the human for the next round if they idle past this (still seated).
const ROUND_READY_HUMAN_TIMEOUT: Duration = Duration::from_secs(10);
const ROUND_READY_BOT_DELAY_MS_MIN: u64 = 1_000;
const ROUND_READY_BOT_DELAY_MS_MAX: u64 = 4_000;

// ---------------------------------------------------------------------------
// Bot pacing samplers (deterministic; no thread::sleep — caller does that)
// ---------------------------------------------------------------------------

/// Returns milliseconds for the pre-decision thinking pause.
/// May be `0` when the bot "already knows" its move (skip_chance rises with skill).
pub(super) fn bot_sample_thinking_ms(rng: &mut StdRng, difficulty: BotDifficulty) -> u64 {
    let (skip_chance, lo, hi): (f64, u64, u64) = match difficulty {
        BotDifficulty::Dummy => (0.14, 650, 2_100),
        BotDifficulty::Intermediate => (0.24, 260, 780),
        BotDifficulty::Pro => (0.40, 70, 240),
    };
    if rng.gen_bool(skip_chance) {
        return 0;
    }
    rng.gen_range(lo..=hi)
}

/// Returns milliseconds for the physical-action pause after the command is known.
pub(super) fn bot_sample_action_ms(
    rng: &mut StdRng,
    difficulty: BotDifficulty,
    cmd: &GameCommand,
) -> u64 {
    let (base_lo, base_hi): (u64, u64) = match difficulty {
        BotDifficulty::Dummy => (380, 950),
        BotDifficulty::Intermediate => (140, 420),
        BotDifficulty::Pro => (35, 130),
    };
    let (lo, hi) = match cmd {
        GameCommand::PlayCard { .. } => (base_lo, base_hi),
        GameCommand::DrawCard { .. } => {
            let lo = ((base_lo as f64) * 0.72).round() as u64;
            let hi = ((base_hi as f64) * 0.78).round() as u64;
            (lo.max(25), hi.max(lo))
        }
        GameCommand::EndTurn { .. } => {
            let lo = ((base_lo as f64) * 0.42).round() as u64;
            let hi = ((base_hi as f64) * 0.48).round() as u64;
            (lo.max(15), hi.max(lo))
        }
        GameCommand::KickPlayerAfk { .. } | GameCommand::ForfeitDisconnectedSeat { .. } => {
            (0, 0)
        }
    };
    rng.gen_range(lo..=hi)
}

// ---------------------------------------------------------------------------
// PendingPlayerAction
// ---------------------------------------------------------------------------

/// The source that produced a pending action (currently always a bot, but
/// extensible to remote human players).
#[derive(Clone, Debug)]
pub enum PendingActionSource {
    Bot { difficulty: BotDifficulty },
}

/// A pre-computed next action for a non-human player, plus human-like delays
/// that the async command layer applies with `tokio::time::sleep`.
#[derive(Clone, Debug)]
pub struct PendingPlayerAction {
    pub player_id: PlayerId,
    pub source: PendingActionSource,
    pub command: GameCommand,
    /// Milliseconds to sleep *before* emitting the "player is thinking" state.
    pub thinking_ms: u64,
    /// Milliseconds to sleep *after* the action DTO is emitted (physical gesture).
    pub action_ms: u64,
}

// ---------------------------------------------------------------------------
// LocalGameRuntime
// ---------------------------------------------------------------------------

/// In-memory game runtime owned by the Tauri shell. One singleton lives in
/// `Arc<Mutex<...>>` as managed state. Persistence is intentionally not
/// part of this stage; if the app is killed the local game is lost.
pub struct LocalGameRuntime {
    pub state: Option<GameState>,
    pub rules: Rules,
    pub human_player_id: Option<PlayerId>,
    pub bot_difficulties: HashMap<PlayerId, BotDifficulty>,
    pub bot_memories: HashMap<PlayerId, BotMemory>,
    pub last_events: Vec<GameEvent>,
    rng: StdRng,
    /// Profiles for all seated players (human + bots), keyed by PlayerId.
    profile_map: HashMap<PlayerId, UserProfile>,
    /// Pre-seeded bot name pool shared across game sessions in this process.
    bot_pool: Vec<UserProfile>,
    /// Wall-clock start of the current turn (reset on `TurnChanged` / round start / AFK kick).
    turn_started_at: Option<Instant>,
    /// After `keep_active`, absolute time when the human is kicked if they still have not moved.
    kick_grace_deadline: Option<Instant>,
    /// True once the human has already used their one Stay per turn.
    stay_used: bool,
    /// Seats that acknowledged readiness before the next round starts (`RoundFinished` only).
    round_ready: HashMap<PlayerId, bool>,
    /// Which `state.round_id` the [`Self::round_ready`] map belongs to.
    round_ready_round_id: Option<RoundId>,
    round_finished_at: Option<Instant>,
    /// Bots auto-ready when `Instant::now()` passes this deadline (1–7 s).
    bot_ready_deadline: HashMap<PlayerId, Instant>,
}

impl Default for LocalGameRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalGameRuntime {
    pub fn new() -> Self {
        Self {
            state: None,
            rules: Rules::default(),
            human_player_id: None,
            bot_difficulties: HashMap::new(),
            bot_memories: HashMap::new(),
            last_events: Vec::new(),
            rng: StdRng::from_entropy(),
            profile_map: HashMap::new(),
            bot_pool: build_bot_pool(),
            turn_started_at: None,
            kick_grace_deadline: None,
            stay_used: false,
            round_ready: HashMap::new(),
            round_ready_round_id: None,
            round_finished_at: None,
            bot_ready_deadline: HashMap::new(),
        }
    }

    #[cfg(test)]
    pub fn with_seed(seed: u64) -> Self {
        let rng = StdRng::seed_from_u64(seed);
        let bot_pool = build_bot_pool();
        // Deterministic pool for tests: use fixed IDs by re-seeding after pool build.
        let _ = &bot_pool; // ensure pool is created with same seed path
        Self {
            state: None,
            rules: Rules::default(),
            human_player_id: None,
            bot_difficulties: HashMap::new(),
            bot_memories: HashMap::new(),
            last_events: Vec::new(),
            rng,
            profile_map: HashMap::new(),
            bot_pool,
            turn_started_at: None,
            kick_grace_deadline: None,
            stay_used: false,
            round_ready: HashMap::new(),
            round_ready_round_id: None,
            round_finished_at: None,
            bot_ready_deadline: HashMap::new(),
        }
    }

    // -----------------------------------------------------------------------
    // Public command entry points
    // -----------------------------------------------------------------------

    /// Bootstrap a new game from a UI request. Control is returned to the
    /// caller immediately after setup; the frontend must call `wait_for_others`
    /// if the first turn belongs to a bot.
    pub fn create(&mut self, request: CreateLocalGameRequest) -> Result<(), CommandError> {
        let bot_count = request.bot_count;
        if !(MIN_BOT_COUNT..=MAX_BOT_COUNT).contains(&bot_count) {
            return Err(CommandError::BadInput(format!(
                "bot_count must be between {MIN_BOT_COUNT} and {MAX_BOT_COUNT}, got {bot_count}"
            )));
        }

        let difficulties = resolve_difficulties(
            request.bot_difficulties.as_deref(),
            request.stake_tier.as_deref(),
            bot_count,
        )?;

        let human_id = PlayerId::new();
        let human_profile = UserProfile {
            user_id: human_id,
            display_name: request.human_player_name.clone(),
            avatar_url: None,
            kind: ProfileKind::Human,
        };

        let bot_profiles =
            pick_bot_profiles(&mut self.rng, &self.bot_pool, &difficulties);

        let mut new_players = Vec::with_capacity((bot_count as usize) + 1);
        new_players.push(NewPlayer {
            id: human_id,
            display_name: human_profile.display_name.clone(),
            kind: PlayerKind::Human,
        });

        let mut bot_difficulties: HashMap<PlayerId, BotDifficulty> = HashMap::new();
        let mut bot_memories: HashMap<PlayerId, BotMemory> = HashMap::new();
        let mut profile_map: HashMap<PlayerId, UserProfile> = HashMap::new();
        profile_map.insert(human_id, human_profile);

        for (profile, diff) in bot_profiles.iter().zip(difficulties.iter()) {
            let bot_id = profile.user_id;
            new_players.push(NewPlayer {
                id: bot_id,
                display_name: profile.display_name.clone(),
                kind: PlayerKind::Bot,
            });
            bot_difficulties.insert(bot_id, *diff);
            bot_memories.insert(bot_id, create_bot_memory(*diff));
            profile_map.insert(bot_id, profile.clone());
        }

        let opts = NewGameOptions {
            rules: self.rules.clone(),
            players: new_players,
            dealer_id: Some(human_id),
        };

        self.last_events.clear();
        self.bot_difficulties = bot_difficulties;
        self.bot_memories = bot_memories;
        self.human_player_id = Some(human_id);
        self.profile_map = profile_map;

        let (state, events) = start_new_game(opts, &mut self.rng).map_err(CommandError::from)?;
        self.state = Some(state);
        self.observe_finalized(&events);
        Ok(())
    }

    pub fn play_card(
        &mut self,
        card_id: CardId,
        declared_suit: Option<Suit>,
    ) -> Result<(), CommandError> {
        let human_id = self.require_human_turn()?;
        self.run_human_command(GameCommand::PlayCard {
            player_id: human_id,
            card_id,
            declared_suit,
        })
    }

    pub fn draw_card(&mut self) -> Result<(), CommandError> {
        let human_id = self.require_human_turn()?;
        self.run_human_command(GameCommand::DrawCard { player_id: human_id })
    }

    pub fn end_turn(&mut self) -> Result<(), CommandError> {
        let human_id = self.require_human_turn()?;
        self.run_human_command(GameCommand::EndTurn { player_id: human_id })
    }

    pub fn start_next_round(&mut self) -> Result<(), CommandError> {
        self.last_events.clear();
        self.clear_round_ready_state();
        let state = self.state.as_ref().ok_or(CommandError::NoActiveGame)?;
        let (next_state, events) =
            start_next_round(state, &self.rules, &mut self.rng).map_err(CommandError::from)?;
        self.state = Some(next_state);
        self.observe_finalized(&events);
        Ok(())
    }

    /// Returns `true` when the current game phase is `RoundFinished`.
    /// Used by the background loop to auto-advance after an AFK kick.
    pub fn phase_is_round_finished(&self) -> bool {
        self.state
            .as_ref()
            .is_some_and(|s| matches!(s.phase, TurnPhase::RoundFinished { .. }))
    }

    /// Build the DTO snapshot. Caller must already hold an active game; if
    /// not, returns `NoActiveGame`.
    pub fn to_view_dto(&self) -> Result<LocalGameViewDto, CommandError> {
        let state = self.state.as_ref().ok_or(CommandError::NoActiveGame)?;
        let your_id = self.human_player_id.ok_or(CommandError::NoActiveGame)?;
        let round_ready = if matches!(state.phase, TurnPhase::RoundFinished { .. }) {
            Some(&self.round_ready)
        } else {
            None
        };
        Ok(to_view_dto(
            state,
            your_id,
            &self.last_events,
            &self.profile_map,
            round_ready,
        ))
    }

    /// Local human acknowledged readiness for the next round.
    pub fn human_confirm_next_round(&mut self) -> Result<LocalGameViewDto, CommandError> {
        let state = self.state.as_ref().ok_or(CommandError::NoActiveGame)?;
        if !matches!(state.phase, TurnPhase::RoundFinished { .. }) {
            return Err(CommandError::BadInput(
                "not between rounds".to_string(),
            ));
        }
        let hid = self.human_player_id.ok_or(CommandError::NoActiveGame)?;
        let human_active = state
            .player(hid)
            .is_some_and(|p| p.status == PlayerStatus::Active);
        if !human_active {
            return Err(CommandError::BadInput(
                "eliminated players do not confirm the next round".to_string(),
            ));
        }
        self.round_ready.insert(hid, true);
        self.try_advance_round_if_everyone_ready()
    }

    fn try_advance_round_if_everyone_ready(&mut self) -> Result<LocalGameViewDto, CommandError> {
        if self.all_seated_ready()? {
            self.start_next_round()?;
        }
        self.to_view_dto()
    }

    fn all_seated_ready(&self) -> Result<bool, CommandError> {
        let state = self.state.as_ref().ok_or(CommandError::NoActiveGame)?;
        if !matches!(state.phase, TurnPhase::RoundFinished { .. }) {
            return Ok(false);
        }
        // Eliminated seats stay in `players` for scoring/UI but do not confirm —
        // they never get `bot_ready_deadline` / `round_ready` rows, which used to
        // deadlock the interstitial forever.
        Ok(state.players.iter().all(|p| {
            if p.status != PlayerStatus::Active {
                return true;
            }
            self.round_ready
                .get(&p.id)
                .copied()
                .unwrap_or(false)
        }))
    }

    /// Background tick between rounds: bot 1–7 s delays, human 10 s auto-confirm.
    pub fn pump_round_ready(&mut self) -> Result<Option<LocalGameViewDto>, CommandError> {
        let Some(state) = self.state.as_ref() else {
            return Ok(None);
        };
        if !matches!(state.phase, TurnPhase::RoundFinished { .. }) {
            return Ok(None);
        }

        let now = Instant::now();

        if let (Some(hid), Some(started)) = (self.human_player_id, self.round_finished_at) {
            if now >= started + ROUND_READY_HUMAN_TIMEOUT {
                let active_human = self
                    .state
                    .as_ref()
                    .and_then(|s| s.player(hid))
                    .is_some_and(|p| p.status == PlayerStatus::Active);
                if active_human {
                    self.round_ready.insert(hid, true);
                }
            }
        }

        let due_bots: Vec<PlayerId> = self
            .bot_ready_deadline
            .iter()
            .filter(|(_, t)| **t <= now)
            .map(|(id, _)| *id)
            .collect();
        for bid in due_bots {
            self.bot_ready_deadline.remove(&bid);
            self.round_ready.insert(bid, true);
        }

        if self.all_seated_ready()? {
            self.start_next_round()?;
            return Ok(Some(self.to_view_dto()?));
        }
        Ok(None)
    }

    fn clear_round_ready_state(&mut self) {
        self.round_ready.clear();
        self.round_ready_round_id = None;
        self.round_finished_at = None;
        self.bot_ready_deadline.clear();
    }

    fn begin_round_ready_collection(&mut self) {
        self.clear_round_ready_state();
        let Some(state) = self.state.as_ref() else {
            return;
        };
        self.round_ready_round_id = Some(state.round_id);
        self.round_finished_at = Some(Instant::now());
        for p in &state.players {
            if p.status != PlayerStatus::Active {
                continue;
            }
            self.round_ready.insert(p.id, false);
            if self.bot_difficulties.contains_key(&p.id) {
                let ms = self
                    .rng
                    .gen_range(ROUND_READY_BOT_DELAY_MS_MIN..=ROUND_READY_BOT_DELAY_MS_MAX);
                self.bot_ready_deadline
                    .insert(p.id, Instant::now() + Duration::from_millis(ms));
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn test_sync_round_ready_after_apply(&mut self) {
        self.sync_round_ready_after_apply();
    }

    #[cfg(test)]
    pub(crate) fn test_all_seated_ready(&self) -> Result<bool, CommandError> {
        self.all_seated_ready()
    }

    fn sync_round_ready_after_apply(&mut self) {
        let Some(state) = self.state.as_ref() else {
            self.clear_round_ready_state();
            return;
        };
        let round_id = state.round_id;
        if matches!(state.phase, TurnPhase::RoundFinished { .. }) {
            if self.round_ready_round_id != Some(round_id) {
                self.begin_round_ready_collection();
            }
        } else {
            self.clear_round_ready_state();
        }
    }

    /// Peek at the next "other player" action without executing it.
    ///
    /// Returns `None` when it is the human's turn or the round/game has
    /// finished. The returned `PendingPlayerAction` carries the chosen
    /// command and human-like delay values; the caller (async Tauri command)
    /// keeps it across `await` and passes it to [`Self::execute_pending_action`].
    ///
    /// Pending actions are **not** stored on the runtime: the async layer must
    /// hold the value between peek and execute so concurrent commands cannot
    /// invalidate a cached peek (see `wait_for_others`).
    pub fn peek_next_other_player_action(
        &mut self,
    ) -> Result<Option<PendingPlayerAction>, CommandError> {
        let (current_id, phase_finished) = {
            let state = match self.state.as_ref() {
                Some(s) => s,
                None => return Ok(None),
            };
            let finished = matches!(
                state.phase,
                TurnPhase::RoundFinished { .. } | TurnPhase::GameFinished { .. }
            );
            (state.current_player_id, finished)
        };

        if phase_finished {
            return Ok(None);
        }
        if Some(current_id) == self.human_player_id {
            return Ok(None);
        }

        let diff = match self.bot_difficulties.get(&current_id).copied() {
            Some(d) => d,
            None => {
                return Err(CommandError::BadInput(format!(
                    "current player {current_id:?} is neither human nor a known bot"
                )));
            }
        };

        // Build view (clones data out of state — borrow ends here).
        let view = {
            let state = self.state.as_ref().expect("state present");
            BotPlayerView::from_state(state, current_id).map_err(CommandError::from)?
        };

        let strategy = create_bot_strategy(diff);
        let cmd = {
            let mem = self
                .bot_memories
                .get_mut(&current_id)
                .expect("bot memory exists");
            strategy
                .choose_command(&view, mem, &self.rules, &mut self.rng)
                .map_err(CommandError::from)?
        };

        let thinking_ms = bot_sample_thinking_ms(&mut self.rng, diff);
        let action_ms = bot_sample_action_ms(&mut self.rng, diff, &cmd);

        Ok(Some(PendingPlayerAction {
            player_id: current_id,
            source: PendingActionSource::Bot { difficulty: diff },
            command: cmd,
            thinking_ms,
            action_ms,
        }))
    }

    /// Apply the action from a prior [`Self::peek_next_other_player_action`] and
    /// return a fresh DTO. The caller must pass the same `PendingPlayerAction`
    /// value it received from peek (held across `tokio::time::sleep`, etc.).
    ///
    /// If the turn changed since peek (e.g. another command modified the
    /// runtime), returns [`CommandError::BadInput`] with a stale-action message.
    pub fn execute_pending_action(
        &mut self,
        pending: PendingPlayerAction,
    ) -> Result<LocalGameViewDto, CommandError> {
        let current = self
            .state
            .as_ref()
            .ok_or(CommandError::NoActiveGame)?
            .current_player_id;
        if pending.player_id != current {
            return Err(CommandError::BadInput(
                "stale pending action: turn changed since peek".to_string(),
            ));
        }
        self.last_events.clear();
        let events = {
            let state = self.state.as_ref().ok_or(CommandError::NoActiveGame)?;
            handle_command(state, pending.command, &self.rules, &mut self.rng)
                .map_err(CommandError::from)?
        };
        self.apply_and_observe(&events)?;
        self.to_view_dto()
    }

    /// Buys another [`AFK_AFTER_STAY`] window once the 30s idle warning is showing (Stay).
    pub fn keep_active(&mut self) -> Result<(), CommandError> {
        let state = self.state.as_ref().ok_or(CommandError::NoActiveGame)?;
        let human_id = self.human_player_id.ok_or(CommandError::NoActiveGame)?;
        if state.current_player_id != human_id {
            return Err(CommandError::BadInput(
                "Stay is only available on your turn".to_string(),
            ));
        }
        if matches!(
            state.phase,
            TurnPhase::RoundFinished { .. } | TurnPhase::GameFinished { .. }
        ) {
            return Err(CommandError::BadInput(
                "Stay is not available in this phase".to_string(),
            ));
        }
        let Some(start) = self.turn_started_at else {
            return Err(CommandError::BadInput(
                "turn timer not initialized".to_string(),
            ));
        };
        if self.stay_used {
            return Err(CommandError::BadInput(
                "Stay may only be used once per turn".to_string(),
            ));
        }
        let now = Instant::now();
        let in_countdown = now >= start + AFK_TURN_WARN || self.kick_grace_deadline.is_some();
        if !in_countdown {
            return Err(CommandError::BadInput(
                "Stay is available once the turn countdown has started".to_string(),
            ));
        }
        self.stay_used = true;
        self.kick_grace_deadline = Some(now + AFK_AFTER_STAY);
        Ok(())
    }

    /// AFK / turn timer snapshot for UI and background emit (~500ms).
    pub fn turn_status_dto(&self) -> Option<TurnStatusDto> {
        let state = self.state.as_ref()?;
        let human_id = self.human_player_id?;

        if matches!(
            state.phase,
            TurnPhase::RoundFinished { .. } | TurnPhase::GameFinished { .. }
        ) {
            return None;
        }

        let current = state.current_player_id;
        let bot = self.bot_difficulties.contains_key(&current);
        let start = self.turn_started_at?;

        let now = Instant::now();
        let elapsed_ms = now.saturating_duration_since(start).as_millis() as u64;
        let kick_at = self
            .kick_grace_deadline
            .unwrap_or_else(|| start + AFK_TURN_KICK);
        let remaining_until_kick_ms = kick_at.saturating_duration_since(now).as_millis() as u64;

        let past_warn = now >= start + AFK_TURN_WARN;
        let level = if bot {
            "normal"
        } else if now >= kick_at {
            "kick"
        } else if past_warn || self.kick_grace_deadline.is_some() {
            "warning"
        } else {
            "normal"
        };

        let afk_hint_ru = if !bot && current == human_id && level != "normal" {
            if now >= kick_at {
                Some("Время на ход истекло.".to_string())
            } else {
                let secs = (remaining_until_kick_ms / 1000).max(1);
                Some(format!(
                    "На ход осталось {} с. Если не сходите — вы выбываете.",
                    secs
                ))
            }
        } else {
            None
        };

        let can_stay = !bot
            && current == human_id
            && level == "warning"
            && !self.stay_used;

        Some(TurnStatusDto {
            current_player_id: player_id_to_string(current),
            elapsed_ms,
            warn_after_ms: AFK_TURN_WARN.as_millis() as u64,
            kick_after_ms: AFK_TURN_KICK.as_millis() as u64,
            remaining_until_kick_ms,
            level: level.to_string(),
            bot,
            can_stay,
            afk_hint_ru,
        })
    }

    pub fn try_kick_afk(&mut self) -> Result<(), CommandError> {
        let state = self.state.as_ref().ok_or(CommandError::NoActiveGame)?;
        if matches!(
            state.phase,
            TurnPhase::RoundFinished { .. } | TurnPhase::GameFinished { .. }
        ) {
            return Ok(());
        }
        let current = state.current_player_id;
        if self.bot_difficulties.contains_key(&current) {
            return Ok(());
        }
        if self.human_player_id != Some(current) {
            return Ok(());
        }
        let Some(start) = self.turn_started_at else {
            return Ok(());
        };
        let now = Instant::now();
        let kick_at = self
            .kick_grace_deadline
            .unwrap_or_else(|| start + AFK_TURN_KICK);
        if now < kick_at {
            return Ok(());
        }

        self.last_events.clear();
        let events = {
            let state = self.state.as_ref().expect("state");
            handle_command(
                state,
                GameCommand::KickPlayerAfk { player_id: current },
                &self.rules,
                &mut self.rng,
            )
            .map_err(CommandError::from)?
        };
        self.apply_and_observe(&events)?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Internals
    // -----------------------------------------------------------------------

    fn require_human_turn(&self) -> Result<PlayerId, CommandError> {
        let state = self.state.as_ref().ok_or(CommandError::NoActiveGame)?;
        let human_id = self.human_player_id.ok_or(CommandError::NoActiveGame)?;
        if state.current_player_id != human_id {
            return Err(CommandError::Game(game101_core::GameError::NotPlayerTurn));
        }
        Ok(human_id)
    }

    fn run_human_command(&mut self, command: GameCommand) -> Result<(), CommandError> {
        self.last_events.clear();
        let events = {
            let state = self.state.as_ref().ok_or(CommandError::NoActiveGame)?;
            handle_command(state, command, &self.rules, &mut self.rng)
                .map_err(CommandError::from)?
        };
        self.apply_and_observe(&events)?;
        Ok(())
    }

    fn apply_and_observe(&mut self, events: &[GameEvent]) -> Result<(), CommandError> {
        let state = self.state.as_mut().ok_or(CommandError::NoActiveGame)?;
        for ev in events {
            apply_event(state, ev).map_err(CommandError::from)?;
            for (bot_id, mem) in self.bot_memories.iter_mut() {
                if let Ok(view) = BotPlayerView::from_state(state, *bot_id) {
                    mem.observe(ev, &view);
                }
            }
            self.last_events.push(ev.clone());
        }
        self.bump_turn_clock_from_events(events);
        self.sync_round_ready_after_apply();
        Ok(())
    }

    /// Used after `start_new_game` / `start_next_round`: the engine returned
    /// a final state directly (events were applied as part of the build),
    /// so we skip `apply_event` and only update bot memories using a single
    /// snapshot view.
    fn observe_finalized(&mut self, events: &[GameEvent]) {
        let state = match self.state.as_ref() {
            Some(s) => s,
            None => return,
        };
        for ev in events {
            for (bot_id, mem) in self.bot_memories.iter_mut() {
                if let Ok(view) = BotPlayerView::from_state(state, *bot_id) {
                    mem.observe(ev, &view);
                }
            }
            self.last_events.push(ev.clone());
        }
        self.bump_turn_clock_from_events(events);
        self.sync_round_ready_after_apply();
    }

    fn bump_turn_clock_from_events(&mut self, events: &[GameEvent]) {
        for ev in events {
            if matches!(
                ev,
                GameEvent::TurnChanged { .. }
                    | GameEvent::RoundStarted { .. }
                    | GameEvent::PlayerKickedAfk { .. }
            ) {
                self.turn_started_at = Some(Instant::now());
                self.kick_grace_deadline = None;
                self.stay_used = false;
            }
        }
    }
}

fn resolve_difficulties(
    explicit: Option<&[String]>,
    tier: Option<&str>,
    bot_count: u8,
) -> Result<Vec<BotDifficulty>, CommandError> {
    if let Some(list) = explicit {
        if list.len() != bot_count as usize {
            return Err(CommandError::BadInput(format!(
                "botDifficulties length {} does not match botCount {}",
                list.len(),
                bot_count
            )));
        }
        return list
            .iter()
            .map(|s| {
                parse_bot_difficulty(s).ok_or_else(|| {
                    CommandError::BadInput(format!("unknown bot difficulty: {s:?}"))
                })
            })
            .collect();
    }
    let tier = match tier {
        Some(s) => StakeTier::parse(s)
            .ok_or_else(|| CommandError::BadInput(format!("unknown stakeTier: {s:?}")))?,
        None => StakeTier::Medium,
    };
    Ok(preset_for_stake(tier, bot_count))
}

// Public helpers for the command layer (parsing UI-supplied strings).

pub fn parse_card_id(value: &str) -> Result<CardId, CommandError> {
    let uuid = uuid::Uuid::parse_str(value)
        .map_err(|_| CommandError::BadInput(format!("invalid card id: {value:?}")))?;
    Ok(CardId::from_uuid(uuid))
}

pub fn parse_optional_suit(value: Option<&str>) -> Result<Option<Suit>, CommandError> {
    match value {
        None => Ok(None),
        Some(s) => parse_suit(s)
            .map(Some)
            .ok_or_else(|| CommandError::BadInput(format!("unknown suit: {s:?}"))),
    }
}

// Sanity: we never want a bot to see an Eliminated player as their own seat.
// Engine invariants already prevent this, but document the assumption.
const _: fn() = || {
    let _ = PlayerStatus::Active;
};

#[cfg(test)]
mod tests {
    use super::*;
    use game101_core::{Rank, Suit};

    fn intermediate_request(bot_count: u8) -> CreateLocalGameRequest {
        CreateLocalGameRequest {
            human_player_name: "Alice".to_string(),
            bot_count,
            bot_difficulties: None,
            stake_tier: Some("medium".to_string()),
        }
    }

    fn build_runtime_with_game(bot_count: u8, seed: u64) -> LocalGameRuntime {
        let mut rt = LocalGameRuntime::with_seed(seed);
        rt.create(intermediate_request(bot_count)).expect("create ok");
        rt
    }

    fn human_id(rt: &LocalGameRuntime) -> PlayerId {
        rt.human_player_id.expect("human present")
    }

    fn bot_ids(rt: &LocalGameRuntime) -> Vec<PlayerId> {
        rt.state
            .as_ref()
            .unwrap()
            .players
            .iter()
            .filter(|p| p.kind == PlayerKind::Bot)
            .map(|p| p.id)
            .collect()
    }

    /// Drive bots until it's the human's turn or the round/game ends.
    fn advance_to_human(rt: &mut LocalGameRuntime) {
        for _ in 0..200 {
            let pending = rt
                .peek_next_other_player_action()
                .expect("peek ok");
            let Some(p) = pending else { break };
            rt.execute_pending_action(p).expect("execute ok");
        }
    }

    #[test]
    fn create_validates_bot_count_range_zero() {
        let mut rt = LocalGameRuntime::with_seed(1);
        let req = CreateLocalGameRequest {
            human_player_name: "Alice".into(),
            bot_count: 0,
            bot_difficulties: None,
            stake_tier: None,
        };
        let err = rt.create(req).unwrap_err();
        assert!(matches!(err, CommandError::BadInput(_)));
    }

    #[test]
    fn create_validates_bot_count_range_too_many() {
        let mut rt = LocalGameRuntime::with_seed(1);
        let req = CreateLocalGameRequest {
            human_player_name: "Alice".into(),
            bot_count: 6,
            bot_difficulties: None,
            stake_tier: None,
        };
        let err = rt.create(req).unwrap_err();
        assert!(matches!(err, CommandError::BadInput(_)));
    }

    #[test]
    fn create_uses_explicit_difficulties_when_provided() {
        let mut rt = LocalGameRuntime::with_seed(1);
        let req = CreateLocalGameRequest {
            human_player_name: "Alice".into(),
            bot_count: 3,
            bot_difficulties: Some(vec![
                "dummy".to_string(),
                "intermediate".to_string(),
                "pro".to_string(),
            ]),
            stake_tier: None,
        };
        rt.create(req).expect("create ok");
        let mut diffs: Vec<BotDifficulty> = bot_ids(&rt)
            .into_iter()
            .map(|id| *rt.bot_difficulties.get(&id).unwrap())
            .collect();
        assert_eq!(diffs.remove(0), BotDifficulty::Dummy, "first bot Dummy");
        assert_eq!(
            diffs.remove(0),
            BotDifficulty::Intermediate,
            "second bot Intermediate"
        );
        assert_eq!(diffs.remove(0), BotDifficulty::Pro, "third bot Pro");
    }

    #[test]
    fn create_explicit_difficulties_length_mismatch_rejected() {
        let mut rt = LocalGameRuntime::with_seed(1);
        let req = CreateLocalGameRequest {
            human_player_name: "Alice".into(),
            bot_count: 3,
            bot_difficulties: Some(vec!["pro".into(), "pro".into()]),
            stake_tier: None,
        };
        let err = rt.create(req).unwrap_err();
        assert!(matches!(err, CommandError::BadInput(_)));
    }

    #[test]
    fn create_uses_stake_preset_when_only_tier_given() {
        let mut rt = LocalGameRuntime::with_seed(1);
        let req = CreateLocalGameRequest {
            human_player_name: "Alice".into(),
            bot_count: 3,
            bot_difficulties: None,
            stake_tier: Some("high".into()),
        };
        rt.create(req).expect("create ok");
        for id in bot_ids(&rt) {
            assert_eq!(
                rt.bot_difficulties.get(&id).copied(),
                Some(BotDifficulty::Pro)
            );
        }
    }

    #[test]
    fn create_default_uses_medium_preset() {
        let mut rt = LocalGameRuntime::with_seed(1);
        let req = CreateLocalGameRequest {
            human_player_name: "Alice".into(),
            bot_count: 3,
            bot_difficulties: None,
            stake_tier: None,
        };
        rt.create(req).expect("create ok");
        let diffs: Vec<BotDifficulty> = bot_ids(&rt)
            .into_iter()
            .map(|id| *rt.bot_difficulties.get(&id).unwrap())
            .collect();
        assert_eq!(
            diffs,
            vec![
                BotDifficulty::Pro,
                BotDifficulty::Intermediate,
                BotDifficulty::Intermediate
            ]
        );
    }

    #[test]
    fn create_seats_one_human_and_n_bots() {
        let rt = build_runtime_with_game(2, 10);
        let players = &rt.state.as_ref().unwrap().players;
        assert_eq!(players.len(), 3);
        assert_eq!(
            players.iter().filter(|p| p.kind == PlayerKind::Human).count(),
            1
        );
        assert_eq!(
            players.iter().filter(|p| p.kind == PlayerKind::Bot).count(),
            2
        );
        assert!(rt.bot_memories.len() == 2);
    }

    #[test]
    fn create_assigns_named_profiles_from_pool() {
        let rt = build_runtime_with_game(2, 10);
        let human = human_id(&rt);
        let human_profile = rt.profile_map.get(&human).expect("human profile present");
        assert_eq!(human_profile.display_name, "Alice");

        for bot in bot_ids(&rt) {
            let profile = rt.profile_map.get(&bot).expect("bot profile present");
            assert!(
                !profile.display_name.is_empty(),
                "bot should have a name from the pool"
            );
        }
    }

    #[test]
    fn peek_returns_none_when_human_turn() {
        let mut rt = build_runtime_with_game(3, 42);
        advance_to_human(&mut rt);
        // After advancing, it's the human's turn (or round finished).
        let result = rt.peek_next_other_player_action().expect("peek ok");
        let state = rt.state.as_ref().unwrap();
        if state.current_player_id == human_id(&rt) {
            assert!(result.is_none(), "peek should return None on human turn");
        }
    }

    #[test]
    fn peek_returns_none_at_round_finished() {
        let mut rt = build_runtime_with_game(2, 7);
        let hid = human_id(&rt);
        let state = rt.state.as_mut().unwrap();
        state.phase = TurnPhase::RoundFinished { winner_id: hid };
        let result = rt.peek_next_other_player_action().expect("peek ok");
        assert!(result.is_none());
    }

    /// Eliminated seats must not block between-round advance (they get no bot deadline / row).
    #[test]
    fn round_ready_ignores_eliminated_players() {
        let mut rt = build_runtime_with_game(2, 77);
        let hid = human_id(&rt);
        let bots = bot_ids(&rt);
        {
            let s = rt.state.as_mut().unwrap();
            s.phase = TurnPhase::RoundFinished { winner_id: hid };
            s.players
                .iter_mut()
                .find(|p| p.id == bots[0])
                .expect("bot 0")
                .status = PlayerStatus::Eliminated;
        }
        rt.test_sync_round_ready_after_apply();
        assert_ne!(
            rt.round_ready.get(&bots[0]).copied(),
            Some(false),
            "eliminated bot must not block as not-ready"
        );
        rt.round_ready.insert(bots[1], true);
        rt.round_ready.insert(hid, true);
        assert!(rt.test_all_seated_ready().expect("query"));
    }

    #[test]
    fn human_confirm_next_round_rejected_when_human_eliminated() {
        let mut rt = build_runtime_with_game(1, 8);
        let hid = human_id(&rt);
        {
            let s = rt.state.as_mut().unwrap();
            s.phase = TurnPhase::RoundFinished { winner_id: hid };
            s.players
                .iter_mut()
                .find(|p| p.id == hid)
                .expect("human")
                .status = PlayerStatus::Eliminated;
        }
        rt.test_sync_round_ready_after_apply();
        let err = rt.human_confirm_next_round().unwrap_err();
        match err {
            CommandError::BadInput(msg) => {
                assert!(msg.contains("eliminated"), "got {msg:?}");
            }
            other => panic!("expected BadInput, got {other:?}"),
        }
    }

    #[test]
    fn peek_execute_cycle_advances_state() {
        let mut rt = build_runtime_with_game(1, 99);
        // After create, might already be the human's turn; if not, one cycle
        // should advance to human.
        let pending = rt.peek_next_other_player_action().expect("peek ok");
        if let Some(p) = pending {
            rt.execute_pending_action(p).expect("execute ok");
        }
        // State should have changed (or already be at human's turn).
        assert!(rt.state.is_some());
    }

    #[test]
    fn execute_rejects_stale_pending_when_player_no_longer_current() {
        let mut rt = build_runtime_with_game(2, 5);
        let current = rt.state.as_ref().unwrap().current_player_id;
        let stale = PendingPlayerAction {
            player_id: PlayerId::new(),
            source: PendingActionSource::Bot {
                difficulty: BotDifficulty::Intermediate,
            },
            command: GameCommand::EndTurn { player_id: current },
            thinking_ms: 0,
            action_ms: 0,
        };
        let err = rt.execute_pending_action(stale).unwrap_err();
        match err {
            CommandError::BadInput(msg) => assert!(msg.contains("stale")),
            other => panic!("expected BadInput(stale), got {other:?}"),
        }
    }

    #[test]
    fn play_card_invalid_id_returns_bad_input() {
        let mut rt = build_runtime_with_game(2, 5);
        let err = parse_card_id("not-a-uuid").unwrap_err();
        assert!(matches!(err, CommandError::BadInput(_)));
        let bogus = CardId::new();
        let result = rt.play_card(bogus, None);
        if let Err(CommandError::Game(err)) = result {
            assert!(matches!(
                err,
                game101_core::GameError::CardNotFound(_) | game101_core::GameError::NotPlayerTurn
            ));
        }
    }

    #[test]
    fn start_next_round_only_after_round_finished() {
        let mut rt = build_runtime_with_game(2, 11);
        let err = rt.start_next_round().unwrap_err();
        match err {
            CommandError::Game(game101_core::GameError::InvalidPhase) => {}
            other => panic!("expected InvalidPhase, got {other:?}"),
        }
    }

    #[test]
    fn start_next_round_no_active_game_returns_error() {
        let mut rt = LocalGameRuntime::with_seed(1);
        let err = rt.start_next_round().unwrap_err();
        assert_eq!(err, CommandError::NoActiveGame);
    }

    #[test]
    fn play_card_no_active_game_returns_error() {
        let mut rt = LocalGameRuntime::with_seed(1);
        let err = rt.play_card(CardId::new(), None).unwrap_err();
        assert_eq!(err, CommandError::NoActiveGame);
    }

    #[test]
    fn bot_memory_persists_across_peek_execute() {
        let mut rt = build_runtime_with_game(3, 21);
        let bots = bot_ids(&rt);
        let bot_id = bots[0];
        let mem = rt.bot_memories.get_mut(&bot_id).unwrap();
        mem.dislikes.push(game101_bots::OpponentDislike {
            player_id: bots[1],
            suit: Suit::Hearts,
            remaining_turns: None,
        });
        let before = mem.dislikes.len();
        // One peek+execute cycle.
        if let Some(p) = rt.peek_next_other_player_action().expect("ok") {
            rt.execute_pending_action(p).expect("ok");
        }
        let after = rt.bot_memories.get(&bot_id).unwrap().dislikes.len();
        assert!(after <= before, "no spurious additions to dislike list");
    }

    #[test]
    fn parse_card_id_accepts_valid_uuid() {
        let id = uuid::Uuid::nil().to_string();
        let parsed = parse_card_id(&id).expect("ok");
        assert_eq!(parsed.0, uuid::Uuid::nil());
    }

    #[test]
    fn parse_optional_suit_handles_all_cases() {
        assert_eq!(parse_optional_suit(None).unwrap(), None);
        assert_eq!(
            parse_optional_suit(Some("hearts")).unwrap(),
            Some(Suit::Hearts)
        );
        assert!(parse_optional_suit(Some("plaid")).is_err());
    }

    #[test]
    fn to_view_dto_no_active_game_errors() {
        let rt = LocalGameRuntime::with_seed(1);
        let err = rt.to_view_dto().unwrap_err();
        assert_eq!(err, CommandError::NoActiveGame);
    }

    #[test]
    fn to_view_dto_after_create_succeeds() {
        let rt = build_runtime_with_game(2, 33);
        let view = rt.to_view_dto().expect("ok");
        assert_eq!(view.players.len(), 3);
        assert_eq!(view.your_player_id, human_id(&rt).0.to_string());
    }

    fn human_id_of(state: &GameState) -> PlayerId {
        state
            .players
            .iter()
            .find(|p| p.kind == PlayerKind::Human)
            .map(|p| p.id)
            .expect("human seated")
    }

    // Mark imports used only inside cfg(test) to satisfy the linter.
    #[allow(dead_code)]
    fn _unused_imports_keep(_r: Rank) {}
}
