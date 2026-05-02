//! All-bot end-to-end simulations.
//!
//! For each seed in `0..SEEDS` we set up a real `GameState`, drive every
//! turn through `BotStrategy::choose_command` + `handle_command`, and walk
//! rounds until the engine emits `GameFinished` (or the command guard
//! trips). After every transition we assert `validate_state` so any deck
//! corruption / phase drift surfaces with a deterministic seed for
//! reproduction.
//!
//! The harness is deliberately kept simple — it mirrors the production
//! [`LocalGameRuntime`](apps/mobile-tauri/src-tauri/src/game/runtime.rs)
//! loop minus the human path, since a Tauri-free harness is sufficient
//! to satisfy the Stage 11 "1000 simulations pass" requirement.

use std::collections::HashMap;

use game101_bots::{
    create_bot_memory, create_bot_strategy, BotDifficulty, BotMemory, BotPlayerView,
};
use game101_core::{
    apply_event, handle_command, start_new_game, start_next_round, validate_state, GameEvent,
    GameState, NewGameOptions, NewPlayer, PlayerId, PlayerKind, Rules, TurnPhase,
};
use rand::rngs::StdRng;
use rand::SeedableRng;
use uuid::Uuid;

const SEEDS: u64 = 1_000;

/// Hard ceiling on commands per simulated game. The Siberian rules guarantee
/// monotonic progress (rounds end, players get eliminated), so any honest
/// game terminates well below this number; the cap exists purely to surface
/// a divergence as a deterministic test failure rather than a hung suite.
const MAX_COMMANDS_PER_GAME: u32 = 200_000;

fn pid(byte: u8) -> PlayerId {
    let mut bytes = [0u8; 16];
    bytes[0] = byte;
    PlayerId::from_uuid(Uuid::from_bytes(bytes))
}

/// Pick a 2..=4 player count and a difficulty for each seat from `seed`.
/// Mixing tiers exercises every strategy code path across the suite.
fn build_setup(seed: u64) -> (Vec<NewPlayer>, HashMap<PlayerId, BotDifficulty>) {
    let bot_count = 2 + (seed % 3) as u8;
    let tiers = [
        BotDifficulty::Dummy,
        BotDifficulty::Intermediate,
        BotDifficulty::Pro,
    ];

    let mut players = Vec::with_capacity(bot_count as usize);
    let mut difficulties = HashMap::with_capacity(bot_count as usize);
    for i in 0..bot_count {
        let id = pid(i + 1);
        players.push(NewPlayer {
            id,
            display_name: format!("Bot{}", i + 1),
            kind: PlayerKind::Bot,
        });
        let diff = tiers[((seed.wrapping_add(i as u64)) % 3) as usize];
        difficulties.insert(id, diff);
    }
    (players, difficulties)
}

fn observe_all(
    events: &[GameEvent],
    state: &GameState,
    memories: &mut HashMap<PlayerId, BotMemory>,
) {
    for ev in events {
        for (bot_id, mem) in memories.iter_mut() {
            if let Ok(view) = BotPlayerView::from_state(state, *bot_id) {
                mem.observe(ev, &view);
            }
        }
    }
}

fn apply_and_observe(
    state: &mut GameState,
    events: &[GameEvent],
    memories: &mut HashMap<PlayerId, BotMemory>,
) {
    for ev in events {
        apply_event(state, ev).expect("apply_event ok");
        for (bot_id, mem) in memories.iter_mut() {
            if let Ok(view) = BotPlayerView::from_state(state, *bot_id) {
                mem.observe(ev, &view);
            }
        }
    }
}

fn run_one_game(seed: u64) {
    let (players, difficulties) = build_setup(seed);
    let mut memories: HashMap<PlayerId, BotMemory> = difficulties
        .iter()
        .map(|(id, diff)| (*id, create_bot_memory(*diff)))
        .collect();

    // Long-run harness: keep ten reversing enabled so this suite continues to
    // stress the direction-flip paths; `Rules::default()` for live play leaves
    // `ten_reverses_direction` false.
    let mut rules = Rules::default();
    rules.ten_reverses_direction = true;
    let mut rng = StdRng::seed_from_u64(seed);

    let opts = NewGameOptions {
        rules: rules.clone(),
        players,
        dealer_id: None,
    };

    let (mut state, events) = start_new_game(opts, &mut rng).expect("start_new_game ok");
    observe_all(&events, &state, &mut memories);
    validate_state(&state).unwrap_or_else(|err| {
        panic!("seed={seed} initial state invalid: {err:?}");
    });

    let mut commands = 0u32;
    loop {
        match state.phase {
            TurnPhase::GameFinished { .. } => break,
            TurnPhase::RoundFinished { .. } => {
                let (next, events) =
                    start_next_round(&state, &rules, &mut rng).expect("start_next_round ok");
                state = next;
                observe_all(&events, &state, &mut memories);
                validate_state(&state).unwrap_or_else(|err| {
                    panic!("seed={seed} state invalid after start_next_round: {err:?}");
                });
                continue;
            }
            _ => {}
        }

        let current_id = state.current_player_id;
        let diff = *difficulties
            .get(&current_id)
            .expect("every seat is a bot in this harness");

        let view = BotPlayerView::from_state(&state, current_id)
            .unwrap_or_else(|err| panic!("seed={seed} cannot build bot view: {err:?}"));

        let strategy = create_bot_strategy(diff);
        let mem = memories.get_mut(&current_id).expect("memory present");
        let cmd = strategy
            .choose_command(&view, mem, &rules, &mut rng)
            .unwrap_or_else(|err| panic!("seed={seed} bot {diff:?} choose_command failed: {err:?}"));

        let events = handle_command(&state, cmd, &rules, &mut rng)
            .unwrap_or_else(|err| panic!("seed={seed} handle_command failed: {err:?}"));
        apply_and_observe(&mut state, &events, &mut memories);
        validate_state(&state).unwrap_or_else(|err| {
            panic!("seed={seed} state invalid after command #{commands}: {err:?}");
        });

        commands += 1;
        assert!(
            commands < MAX_COMMANDS_PER_GAME,
            "seed={seed} exceeded {MAX_COMMANDS_PER_GAME} commands without finishing — likely an infinite loop",
        );
    }
}

#[test]
fn thousand_seeded_games_finish_with_valid_state() {
    for seed in 0..SEEDS {
        run_one_game(seed);
    }
}
