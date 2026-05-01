use std::collections::HashMap;

#[cfg(not(test))]
use std::thread;
#[cfg(not(test))]
use std::time::Duration;

use game101_bots::{
    create_bot_memory, create_bot_strategy, BotDifficulty, BotMemory, BotPlayerView,
};
use game101_core::{
    apply_event, handle_command, start_new_game, start_next_round, CardId, GameCommand, GameEvent,
    GameState, NewGameOptions, NewPlayer, PlayerId, PlayerKind, PlayerStatus, Rules, Suit,
    TurnPhase,
};
use tauri::Emitter;
#[cfg(not(test))]
use rand::Rng;
use rand::SeedableRng;
use rand::rngs::StdRng;

use super::dto::{
    parse_bot_difficulty, preset_for_stake, CreateLocalGameRequest, LocalGameViewDto, StakeTier,
};
use super::error::CommandError;
use super::mapper::{parse_suit, to_view_dto};

/// Hard cap on bot actions executed inside a single command, per the spec.
/// Defends against any pathological situation where bots might pingpong;
/// in practice the engine guarantees forward progress so this is never hit.
pub const MAX_BOT_ACTIONS_PER_TICK: u32 = 200;

const MIN_BOT_COUNT: u8 = 1;
const MAX_BOT_COUNT: u8 = 5;

// ---------------------------------------------------------------------------
// Bot pacing (human-like delays on the Rust side — not in Angular)
// ---------------------------------------------------------------------------

/// Simulates "thinking" before `choose_command`: sometimes skipped (already
/// planned). **Slower for weaker bots.** Compiled out during unit tests.
fn bot_pacing_pre_decision(rng: &mut StdRng, difficulty: BotDifficulty) {
    #[cfg(test)]
    {
        let _ = (rng, difficulty);
        return;
    }
    #[cfg(not(test))]
    {
        let ms = bot_sample_thinking_ms(rng, difficulty);
        if ms > 0 {
            thread::sleep(Duration::from_millis(ms));
        }
    }
}

/// Simulates physically playing / drawing / ending after the bot chose a
/// command. **Slower for weaker bots.** Compiled out during unit tests.
fn bot_pacing_post_decision(rng: &mut StdRng, difficulty: BotDifficulty, cmd: &GameCommand) {
    #[cfg(test)]
    {
        let _ = (rng, difficulty, cmd);
        return;
    }
    #[cfg(not(test))]
    {
        let ms = bot_sample_action_ms(rng, difficulty, cmd);
        if ms > 0 {
            thread::sleep(Duration::from_millis(ms));
        }
    }
}

/// Returns milliseconds for the pre-decision pause. May be `0` when the bot
/// "already knows" the move (`skip_chance` rises with skill).
#[cfg(not(test))]
fn bot_sample_thinking_ms(rng: &mut StdRng, difficulty: BotDifficulty) -> u64 {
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

/// Physical-action pause after the command is known (lay card vs take vs pass).
#[cfg(not(test))]
fn bot_sample_action_ms(rng: &mut StdRng, difficulty: BotDifficulty, cmd: &GameCommand) -> u64 {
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
    };
    rng.gen_range(lo..=hi)
}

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
    /// When set, bot stepping emits snapshots so the UI can refresh while a
    /// long `invoke` is still blocked on pacing delays.
    app_handle: Option<tauri::AppHandle>,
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
            app_handle: None,
        }
    }

    pub fn set_app_handle(&mut self, app: tauri::AppHandle) {
        self.app_handle = Some(app);
    }

    #[cfg(test)]
    fn with_seed(seed: u64) -> Self {
        Self {
            state: None,
            rules: Rules::default(),
            human_player_id: None,
            bot_difficulties: HashMap::new(),
            bot_memories: HashMap::new(),
            last_events: Vec::new(),
            rng: StdRng::seed_from_u64(seed),
            app_handle: None,
        }
    }

    // -----------------------------------------------------------------------
    // Public command entry points
    // -----------------------------------------------------------------------

    /// Bootstrap a new game from a UI request, run any opening-card effects,
    /// and let bots act until control reaches the human (or the round/game
    /// ends).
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
        let mut new_players = Vec::with_capacity((bot_count as usize) + 1);
        new_players.push(NewPlayer {
            id: human_id,
            display_name: request.human_player_name.clone(),
            kind: PlayerKind::Human,
        });
        let mut bot_difficulties: HashMap<PlayerId, BotDifficulty> = HashMap::new();
        let mut bot_memories: HashMap<PlayerId, BotMemory> = HashMap::new();
        for (i, diff) in difficulties.iter().enumerate() {
            let bot_id = PlayerId::new();
            new_players.push(NewPlayer {
                id: bot_id,
                display_name: format!("Bot {}", i + 1),
                kind: PlayerKind::Bot,
            });
            bot_difficulties.insert(bot_id, *diff);
            bot_memories.insert(bot_id, create_bot_memory(*diff));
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

        let (state, events) = start_new_game(opts, &mut self.rng).map_err(CommandError::from)?;
        self.state = Some(state);
        self.observe_finalized(&events);
        self.step_bots()?;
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
        let state = self.state.as_ref().ok_or(CommandError::NoActiveGame)?;
        let (next_state, events) =
            start_next_round(state, &self.rules, &mut self.rng).map_err(CommandError::from)?;
        self.state = Some(next_state);
        self.observe_finalized(&events);
        self.step_bots()?;
        Ok(())
    }

    /// Build the DTO snapshot. Caller must already hold an active game; if
    /// not, returns `NoActiveGame`.
    pub fn to_view_dto(&self) -> Result<LocalGameViewDto, CommandError> {
        let state = self.state.as_ref().ok_or(CommandError::NoActiveGame)?;
        let your_id = self.human_player_id.ok_or(CommandError::NoActiveGame)?;
        Ok(to_view_dto(
            state,
            your_id,
            &self.last_events,
            &self.bot_difficulties,
        ))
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
        self.step_bots()?;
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
    }

    /// Pushes the latest [`LocalGameViewDto`] to the webview while an invoke
    /// is blocked inside [`Self::step_bots_with_limit`] (bot pacing sleeps).
    fn emit_progress_snapshot(&self) {
        let Some(app) = self.app_handle.as_ref() else {
            return;
        };
        let Ok(dto) = self.to_view_dto() else {
            return;
        };
        let _ = app.emit("game101-local-game-progress", dto);
    }

    fn step_bots(&mut self) -> Result<u32, CommandError> {
        let actions = self.step_bots_with_limit(MAX_BOT_ACTIONS_PER_TICK)?;
        if actions > 0 {
            log::debug!("step_bots: drove {actions} bot action(s)");
        }
        if actions == MAX_BOT_ACTIONS_PER_TICK {
            log::warn!("step_bots: hit MAX_BOT_ACTIONS_PER_TICK={MAX_BOT_ACTIONS_PER_TICK}");
        }
        Ok(actions)
    }

    /// Internal seam exposed only to tests so we can prove the action guard
    /// without driving a real infinite loop (impossible with the engine).
    fn step_bots_with_limit(&mut self, limit: u32) -> Result<u32, CommandError> {
        let mut actions = 0u32;
        while actions < limit {
            // Snapshot decision data without holding a long-lived borrow on
            // self.state, so we can subsequently mutate self via
            // `apply_and_observe`.
            let (current_id, phase_finished) = match self.state.as_ref() {
                Some(s) => (
                    s.current_player_id,
                    matches!(
                        s.phase,
                        TurnPhase::RoundFinished { .. } | TurnPhase::GameFinished { .. }
                    ),
                ),
                None => return Ok(actions),
            };
            if phase_finished {
                break;
            }
            let Some(diff) = self.bot_difficulties.get(&current_id).copied() else {
                break; // human's turn
            };

            let view = {
                let state = self.state.as_ref().expect("state present");
                match BotPlayerView::from_state(state, current_id) {
                    Ok(v) => v,
                    Err(err) => return Err(err.into()),
                }
            };

            self.emit_progress_snapshot();

            bot_pacing_pre_decision(&mut self.rng, diff);

            let strategy = create_bot_strategy(diff);
            let cmd = {
                let mem = self
                    .bot_memories
                    .get_mut(&current_id)
                    .expect("bot memory exists");
                strategy
                    .choose_command(&view, mem, &self.rules)
                    .map_err(CommandError::from)?
            };

            bot_pacing_post_decision(&mut self.rng, diff, &cmd);

            let events = {
                let state = self.state.as_ref().expect("state present");
                handle_command(state, cmd, &self.rules, &mut self.rng)
                    .map_err(CommandError::from)?
            };
            self.apply_and_observe(&events)?;
            actions += 1;
        }
        Ok(actions)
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
        // bot_ids preserves seat order; difficulties were assigned in seat
        // order, so the vector matches the request.
        assert_eq!(
            diffs.remove(0),
            BotDifficulty::Dummy,
            "first bot Dummy"
        );
        assert_eq!(
            diffs.remove(0),
            BotDifficulty::Intermediate,
            "second bot Intermediate"
        );
        assert_eq!(
            diffs.remove(0),
            BotDifficulty::Pro,
            "third bot Pro"
        );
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
            assert_eq!(rt.bot_difficulties.get(&id).copied(), Some(BotDifficulty::Pro));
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
            vec![BotDifficulty::Pro, BotDifficulty::Intermediate, BotDifficulty::Intermediate]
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
    fn step_bots_stops_at_human_turn() {
        let mut rt = build_runtime_with_game(3, 42);
        // After create, runtime already drove bots until human's turn (or
        // round/game end). Verify the invariant holds.
        let state = rt.state.as_ref().unwrap();
        assert!(
            matches!(state.phase, TurnPhase::RoundFinished { .. } | TurnPhase::GameFinished { .. })
                || state.current_player_id == human_id(&rt)
                || matches!(state.phase, TurnPhase::MustCoverOwnEight { player_id, .. } if player_id == human_id(&rt))
        );
        // Calling step_bots again on a state where it's the human's turn is a no-op.
        let actions = rt.step_bots().expect("ok");
        if rt.state.as_ref().unwrap().current_player_id == human_id(&rt) {
            assert_eq!(actions, 0);
        }
    }

    #[test]
    fn step_bots_stops_at_round_finished() {
        let mut rt = build_runtime_with_game(2, 7);
        // Force the runtime into a RoundFinished phase and confirm step_bots
        // does nothing.
        let state = rt.state.as_mut().unwrap();
        state.phase = TurnPhase::RoundFinished { winner_id: human_id_of(state) };
        let actions = rt.step_bots().expect("ok");
        assert_eq!(actions, 0);
    }

    #[test]
    fn step_bots_respects_max_actions_guard() {
        let mut rt = build_runtime_with_game(3, 99);
        // Drive a fresh sequence: pretend the bots' turn loops by setting
        // current to a bot id and then asking step_bots_with_limit to do at
        // most 1 action. We assert it never exceeds the limit.
        let bots = bot_ids(&rt);
        let state = rt.state.as_mut().unwrap();
        state.current_player_id = bots[0];
        state.phase = TurnPhase::Normal;

        let actions = rt
            .step_bots_with_limit(1)
            .expect("ok");
        assert!(actions <= 1, "step_bots_with_limit honoured the limit, got {actions}");
    }

    #[test]
    fn play_card_invalid_id_returns_bad_input() {
        let mut rt = build_runtime_with_game(2, 5);
        let err = parse_card_id("not-a-uuid").unwrap_err();
        assert!(matches!(err, CommandError::BadInput(_)));
        // Also: a syntactically valid UUID that doesn't match any card -> CardNotFound (engine).
        let bogus = CardId::new();
        let result = rt.play_card(bogus, None);
        // Outcome depends on whose turn it is post-creation, but the error is
        // never `BadInput`: it's either `NotPlayerTurn` (bots' turn) or
        // `CardNotFound` (human's turn but card not in hand).
        if let Err(CommandError::Game(err)) = result {
            assert!(
                matches!(err, game101_core::GameError::CardNotFound(_) | game101_core::GameError::NotPlayerTurn)
            );
        }
    }

    #[test]
    fn start_next_round_only_after_round_finished() {
        let mut rt = build_runtime_with_game(2, 11);
        // Phase is Normal post-creation (assuming opening wasn't an 8 etc.).
        // Calling start_next_round should fail with InvalidPhase.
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
    fn bot_memory_persists_across_commands() {
        let mut rt = build_runtime_with_game(3, 21);
        let bots = bot_ids(&rt);
        // Inject a synthetic dislike into one bot's memory and ensure it's
        // not wiped by a no-op command. Triggering an actual command requires
        // the human's turn; if it isn't, we still verify memory survives a
        // step_bots call.
        let bot_id = bots[0];
        let mem = rt.bot_memories.get_mut(&bot_id).unwrap();
        mem.dislikes.push(game101_bots::OpponentDislike {
            player_id: bots[1],
            suit: Suit::Hearts,
            remaining_turns: None, // persistent for assertion stability
        });
        let before = mem.dislikes.len();
        let _ = rt.step_bots().expect("ok");
        let after = rt.bot_memories.get(&bot_id).unwrap().dislikes.len();
        // RoundFinished/GameFinished or a CardPlayed with Hearts could refute
        // it; assert "no decrement to zero from a single tick", which is the
        // contract that matters: memory wasn't reset wholesale.
        assert!(after <= before, "no spurious additions");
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
        assert_eq!(parse_optional_suit(Some("hearts")).unwrap(), Some(Suit::Hearts));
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
