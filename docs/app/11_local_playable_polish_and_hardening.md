# Stage 11 — Local Playable Polish and Hardening

## Goal
Stabilize first local-only version for internal testing.

## Core invariants
Implement:
```rust
pub fn validate_state(state: &GameState) -> Result<(), GameError>;
```
Check:
- every card appears once across deck/discard/hands;
- total card count is 36;
- current player exists and is active unless round/game finished;
- discard pile is not empty during normal play;
- eliminated players do not have cards;
- phase player IDs exist.

## Simulation tests
Run many bot games:
```rust
for seed in 0..1000 { run_game_until_finished(seed); }
```
Guard max command count to catch infinite loops.

## Bot hardening
Bots must never panic and must handle:
- 8 phase;
- empty/refilled deck;
- queen;
- round finish;
- game finish.

## UI hardening
Disable impossible actions. Show loading. Show dismissible error. Prevent double-click command spam.

## Logs
Add Tauri logs around:
- game creation;
- human command;
- bot loop;
- errors.
Do not log hidden cards unless debug mode.

## Documentation
Create `/docs/local-playable.md` with:
- how to run;
- implemented features;
- limitations;
- known non-goals: online, auth, friends, wallet, cosmetics, moderation, Bluetooth, pass-and-play.

## Verification
Run:
```bash
cargo test
cargo check
npm run build
```

## Done criteria
Full local game is stable, 1000 simulations pass, UI does not crash on invalid actions.
