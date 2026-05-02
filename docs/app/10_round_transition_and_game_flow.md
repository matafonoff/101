# Stage 10 — Round Transition and Full Local Flow

## Goal
Make multi-round local game flow complete.

## Tasks

### Core
Ensure `start_next_round` works and is tested:
- preserves scores;
- skips eliminated players;
- rotates dealer;
- increments round;
- ends game when one active player remains.

### Tauri
Expose `start_next_round`. Include `round_winner_id`, `game_winner_id`, `last_events` in DTO.

### Angular
Store method:
```ts
public async startNextRound(): Promise<void>;
```
Computed:
- `roundWinner`;
- `gameWinner`;
- `canStartNextRound`.

### UI
- round result panel;
- next round button;
- game finished panel;
- new game button.

## Tests
- next round skips eliminated players;
- dealer rotates;
- game finishes;
- UI can start next round without reload.

## Done criteria
A user can play from game creation to final winner without restarting the app.
