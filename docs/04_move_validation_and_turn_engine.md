# Stage 04 — Move Validation and Turn Engine

## Goal
Implement the core reducer: command -> events -> state transition.

## Crate
`/crates/game101-core`

## Public API
Create `src/engine.rs`:
```rust
pub fn handle_command<R: Rng + ?Sized>(state: &GameState, command: GameCommand, rules: &Rules, rng: &mut R) -> Result<Vec<GameEvent>, GameError>;
pub fn apply_event(state: &mut GameState, event: &GameEvent) -> Result<(), GameError>;
pub fn apply_events(state: &mut GameState, events: &[GameEvent]) -> Result<(), GameError>;
pub fn can_cover(candidate: &Card, top: &Card, declared_suit: Option<Suit>, rules: &Rules) -> bool;
```

## Validation rules
- command player must be current player;
- card must exist in player's hand;
- card must cover by effective suit, rank, or queen;
- effective suit is declared suit if set, otherwise top card suit;
- queen requires `declared_suit`;
- non-queen ignores or rejects declared suit consistently.

## Normal phase
Allowed: `PlayCard`, `DrawCard`, `EndTurn` only after draw.
- Draw is allowed even if player has valid moves.
- After drawing, player may play or end turn.
- Track `drawn_cards_this_turn`.

## Eight phase
`MustCoverOwnEight` allows only same player:
- `PlayCard` if it covers the 8 by suit/rank/queen;
- `DrawCard`.
Disallow `EndTurn` until covered. If next card is another 8, remain in must-cover phase.

## Special effects
- 6 -> next draws 1 and skips.
- 7 -> next draws 2 and skips.
- K♠ -> next draws 4 and skips.
- Ace -> next skips.
- Queen -> declare suit.
- 10 -> reverse direction if enabled.

## Duel logic
When exactly 2 active players:
- 6/7/K♠/Ace causes opponent to draw/skip and returns turn to the same player;
- if same player has no cards, force that player to draw 1 and continue;
- chains must work.

## Turn advancement
Implement helper for next active player respecting direction and skipped players. If reduced to 2 active players, use duel behavior.

## Tests
At minimum:
1. queen covers any card;
2. same suit/rank covers;
3. invalid card rejected;
4. out-of-turn rejected;
5. 6/7/K♠/Ace effects;
6. 10 reverse in 3-player game;
7. 8 phase blocks end turn;
8. draw while covering 8;
9. 8+8 keeps cover phase;
10. 1v1 special cards return turn;
11. 1v1 last special card forces draw;
12. chain 6+7+Ace+8+10 works;
13. deck refill during draw works.

## Done criteria
A legal sequence of commands can drive a complete round at core level. Invalid commands return errors, not panics.
