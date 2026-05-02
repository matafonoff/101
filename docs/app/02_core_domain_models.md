# Stage 02 — Game Core Domain Models

## Goal
Implement the pure Rust domain model for Game 101. No gameplay reducer yet.

## Crate
`/crates/game101-core`

## Required modules
```text
src/lib.rs
src/card.rs
src/player.rs
src/rules.rs
src/state.rs
src/command.rs
src/event.rs
src/error.rs
```

## Dependencies
Add:
```toml
serde = { version = "1", features = ["derive"] }
rand = "0.8"
thiserror = "1"
uuid = { version = "1", features = ["v4", "serde"] }
```

## Domain types
Implement strong IDs: `CardId`, `PlayerId`, `RoundId`, `GameId` wrapping `Uuid`. Derive `Clone`, `Copy`, `Debug`, `PartialEq`, `Eq`, `Hash`, `Serialize`, `Deserialize`.

Implement:
```rust
pub enum Suit { Clubs, Diamonds, Hearts, Spades }
pub enum Rank { Six, Seven, Eight, Nine, Ten, Jack, Queen, King, Ace }
pub struct Card { pub id: CardId, pub suit: Suit, pub rank: Rank }
```

## Player model
```rust
pub enum PlayerKind { Human, Bot }
pub enum PlayerStatus { Active, Eliminated }
pub struct PlayerState {
    pub id: PlayerId,
    pub display_name: String,
    pub kind: PlayerKind,
    pub status: PlayerStatus,
    pub hand: Vec<Card>,
    pub total_score: i32,
}
```

## Direction and phase
```rust
pub enum Direction { Clockwise, CounterClockwise }
impl Direction { pub fn reversed(self) -> Self; pub fn step(self) -> isize; }

pub enum TurnPhase {
    Normal,
    MustCoverOwnEight { player_id: PlayerId, eight_card_id: CardId },
    ChooseSuit { player_id: PlayerId, queen_card_id: CardId },
    RoundFinished { winner_id: PlayerId },
    GameFinished { winner_id: PlayerId },
}
```

## Rules
Create `Rules` with default Siberian rules: 101 target, exact ±101 reset, 4 cards regular, dealer 3, opening card applies effects, queen covers any and requires suit, 6/7/K♠ penalties, ace skip, 8 must be covered, 10 reverses direction, draw after valid move is allowed, play after draw is allowed.

## GameState
```rust
pub struct GameState {
    pub id: GameId,
    pub round_id: RoundId,
    pub players: Vec<PlayerState>,
    pub dealer_id: PlayerId,
    pub current_player_id: PlayerId,
    pub direction: Direction,
    pub deck: Vec<Card>,
    pub discard_pile: Vec<Card>,
    pub declared_suit: Option<Suit>,
    pub phase: TurnPhase,
    pub round_number: u32,
    pub drawn_cards_this_turn: u32,
}
```

Add helpers: `top_discard`, `active_players_count`, `is_duel`, `player`, `player_mut`.

## Commands
```rust
pub enum GameCommand {
    PlayCard { player_id: PlayerId, card_id: CardId, declared_suit: Option<Suit> },
    DrawCard { player_id: PlayerId },
    EndTurn { player_id: PlayerId },
}
```

## Events
Implement internal full event enum with: `RoundStarted`, `CardPlayed`, `CardsDrawn`, `TurnSkipped`, `SuitDeclared`, `DirectionChanged`, `TurnChanged`, `RoundFinished`, `ScoreApplied`, `PlayerEliminated`, `GameFinished`.

## Errors
Use `thiserror`: `PlayerNotFound`, `CardNotFound`, `NotPlayerTurn`, `InvalidPhase`, `InvalidMove`, `MustCoverOwnEight`, `MustChooseSuit`, `CannotEndTurn`, `DeckEmptyInvariantBroken`, `NotEnoughPlayers`, `TooManyPlayers`.

## Tests
- default rules values;
- direction reverse/step;
- state helper counts active players;
- IDs serialize/deserialize;
- top discard returns expected card.

## Done criteria
`cargo test` passes. All models are serializable. No gameplay logic beyond helpers.
