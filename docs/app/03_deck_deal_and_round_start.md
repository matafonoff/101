# Stage 03 — Deck, Shuffle, Deal, and Round Start

## Goal
Implement 36-card deck generation, shuffle, initial deal, dealer opening card, discard pile, and initial special-card effects.

## Crate
`/crates/game101-core`

## Tasks

### Deck
Create `src/deck.rs`:
```rust
pub fn create_deck_36() -> Vec<Card>;
pub fn shuffle_deck<R: Rng + ?Sized>(deck: &mut [Card], rng: &mut R);
```
The deck must contain 36 unique cards: ranks 6..A for each suit.

### New game options
```rust
pub struct NewGameOptions { pub players: Vec<NewPlayer>, pub dealer_id: Option<PlayerId>, pub rules: Rules }
pub struct NewPlayer { pub id: PlayerId, pub display_name: String, pub kind: PlayerKind }
```

### Start game
Implement:
```rust
pub fn start_new_game<R: Rng + ?Sized>(options: NewGameOptions, rng: &mut R) -> Result<(GameState, Vec<GameEvent>), GameError>;
```
Rules:
- validate 2..=6 players;
- shuffle deck;
- choose dealer from option or first player;
- regular players get 4 cards;
- dealer gets 3 cards;
- one card is placed to discard pile as dealer's opening move;
- opening card effects apply immediately if enabled;
- round number = 1;
- all total scores = 0.

### Refill deck
Implement:
```rust
pub fn refill_deck_from_discard<R: Rng + ?Sized>(state: &mut GameState, rng: &mut R) -> Result<(), GameError>;
```
Keep top discard on table. Shuffle all other discard cards into deck.

### Draw helper
Internal helper:
```rust
fn draw_cards<R: Rng + ?Sized>(state: &mut GameState, player_id: PlayerId, count: usize, rng: &mut R) -> Result<Vec<Card>, GameError>;
```
It must refill deck if needed.

### Initial effects
Treat opening card as dealer's move.
- 6: next player draws 1 and skips.
- 7: next player draws 2 and skips.
- K♠: next player draws 4 and skips.
- Ace: next player skips.
- 8: phase becomes `MustCoverOwnEight` for dealer.
- Queen: declare queen's own suit by default and continue.
- 10: reverse direction if enabled.

## Tests
- deck has 36 cards and unique IDs;
- each suit/rank combination exists;
- deal counts are correct;
- discard has one opening card;
- invalid player count rejected;
- refill keeps top discard;
- each opening special effect works.

## Done criteria
`cargo test` passes. New game can be initialized entirely from Rust.
