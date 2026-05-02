# Stage 06 — Local Bots Core

## Goal
Implement Rust bots usable both locally and later on server.

## Crate
`/crates/game101-bots`

## Design
Bots must use only a limited view, not hidden state.

```rust
pub trait BotStrategy {
    fn choose_command(&self, view: &BotPlayerView, rules: &Rules) -> Result<GameCommand, BotError>;
}
```

## BotPlayerView
```rust
pub struct BotPlayerView {
    pub player_id: PlayerId,
    pub hand: Vec<Card>,
    pub top_discard: Card,
    pub declared_suit: Option<Suit>,
    pub phase: TurnPhase,
    pub current_player_id: PlayerId,
    pub active_players_count: usize,
    pub drawn_cards_this_turn: u32,
}
```

## DumbBot
- if not bot turn -> `NotBotTurn`;
- play first valid card;
- if queen, declare most common suit in hand;
- if no valid card, draw;
- if already drew and no valid card, end turn in normal phase;
- must cover 8 if in eight phase, otherwise draw.

## NormalBot
Simple heuristics:
- prefer finishing move;
- prefer lowering hand score;
- use penalty cards when useful;
- avoid wasting queen too early;
- choose declared suit by most common suit in remaining hand;
- in must-cover-eight, use cheapest valid covering card.

## Helpers
```rust
pub fn find_playable_cards(...);
pub fn choose_declared_suit(hand: &[Card]) -> Suit;
pub fn card_tactical_weight(card: &Card) -> i32;
```

## Factory
```rust
pub enum BotDifficulty { Dumb, Normal }
pub fn create_bot_strategy(difficulty: BotDifficulty) -> Box<dyn BotStrategy>;
```

## Tests
- DumbBot plays first valid card;
- DumbBot draws if no card;
- queen suit selection;
- NormalBot prefers finish;
- Bot handles 8;
- Bot cannot act outside turn.

## Done criteria
Bots compile, tests pass, and no bot requires hidden state.
