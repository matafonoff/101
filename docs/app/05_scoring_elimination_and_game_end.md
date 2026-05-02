# Stage 05 — Scoring, Elimination, and Game End

## Goal
Implement scoring, round finish, exact ±101 reset, elimination, next round, and game finish.

## Crate
`/crates/game101-core`

## Scoring API
Create `src/scoring.rs`:
```rust
pub fn card_score(card: &Card) -> i32;
pub fn hand_score(cards: &[Card]) -> i32;
pub fn finish_bonus(last_card: &Card) -> i32;
pub fn apply_total_score_rule(total: i32) -> ScoreRuleResult;
```

Values: 6=6, 7=7, 8=8, 9=0, 10=10, J=2, Q=3, K=4, A=11.

Special:
- one-card queen in hand = 20;
- one-card spade queen in hand = 40;
- finish regular queen = -20;
- finish spade queen = -40.

## Round finish
Round ends when a player has no cards, except:
- cannot finish with 8 by default;
- in duel, if the last card returns turn to the same player, force draw and continue.

If final card is 6/7/K♠ in multiplayer, apply penalty draw to next player before scoring.

## Score application
At round finish:
- winner gets finish bonus if any;
- other active players get hand score;
- exact 101 or -101 resets to 0;
- after reset check, total > 101 eliminates player.

## Next round
Implement:
```rust
pub fn start_next_round<R: Rng + ?Sized>(state: &GameState, rules: &Rules, rng: &mut R) -> Result<(GameState, Vec<GameEvent>), GameError>;
```
Rules:
- preserve players, scores, statuses;
- eliminated players are not dealt cards;
- dealer rotates to next active player;
- round number increments;
- if one active player remains, emit/set game finished.

## Tests
- all card scores;
- queen hand special values;
- finish queen bonuses;
- exact 101/-101 reset;
- 102 eliminates;
- eliminated player skipped next round;
- game ends with one active player;
- final penalty card can increase opponent score before scoring;
- duel last ace/six does not finish if turn returns.

## Done criteria
Multiple rounds can run in core. Score and elimination are deterministic and tested.
