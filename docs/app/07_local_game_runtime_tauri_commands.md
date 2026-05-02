# Stage 07 — Local Game Runtime and Tauri Commands

## Goal
Expose Rust core and bots to Angular through Tauri commands using an in-memory local runtime.

## Location
`/apps/mobile-tauri/src-tauri`

## Runtime
```rust
pub struct LocalGameRuntime {
    pub state: Option<GameState>,
    pub rules: Rules,
    pub bot_difficulties: HashMap<PlayerId, BotDifficulty>,
    pub last_events: Vec<GameEvent>,
}
```
Use `Arc<Mutex<LocalGameRuntime>>` as Tauri managed state.

No persistence. If app is killed, local game is lost.

## DTOs
Create DTOs instead of exposing raw domain objects:
```rust
pub struct CreateLocalGameRequest { pub human_player_name: String, pub bot_count: u8 }
pub struct LocalGameViewDto { pub players: Vec<PlayerViewDto>, pub current_player_id: String, pub your_player_id: String, pub top_discard: CardDto, pub declared_suit: Option<String>, pub phase: String, pub your_hand: Vec<CardDto>, pub can_end_turn: bool, pub round_number: u32, pub last_events: Vec<GameEventDto>, pub round_winner_id: Option<String>, pub game_winner_id: Option<String> }
pub struct CardDto { pub id: String, pub suit: String, pub rank: String }
```

Events for UI must not expose hidden bot card identities. For bot draw events, expose count only.

## Commands
Implement and register:
```rust
create_local_game(request) -> LocalGameViewDto
play_card(card_id, declared_suit) -> LocalGameViewDto
draw_card() -> LocalGameViewDto
end_turn() -> LocalGameViewDto
start_next_round() -> LocalGameViewDto
```

## Bot auto-play
After each human command, run bots until:
- current player is human;
- round finished;
- game finished;
- max bot action guard exceeded.

Use `MAX_BOT_ACTIONS_PER_TICK = 200`.

## Error handling
Map errors to readable strings. Never panic on invalid UI action.

## Done criteria
Angular can create a game, play/draw/end turn, and bots respond automatically.
