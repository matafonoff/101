# Stage 10 — Server-Side Bots

## Goal

Enable server-side bots in online rooms.

Local app bots remain offline-only and must not be uploaded to server.

## Bot source

Use existing crate:

```text
/crates/game101-bots
```

Server bots are represented as persistent users with:

```text
users.user_kind = 'bot'
```

## BotService

Create:

```rust
pub struct BotService {
    strategies: HashMap<BotDifficulty, Arc<dyn BotStrategy>>,
    timing: BotTimingConfig,
}
```

## BotTimingConfig

```rust
pub struct BotTimingConfig {
    pub min_delay_ms: u64,
    pub max_delay_ms: u64,
    pub consider_client_ping: bool,
}
```

For MVP:

- random delay between min/max;
- `consider_client_ping = false` or ignored.

Future behavior:

- track human client ping;
- avoid bot acting faster than network-visible flow;
- smooth bot response time.

## Scheduling

When current player is bot:

1. RoomActor creates `BotPlayerView`.
2. BotService selects command.
3. Delay task waits configured delay.
4. Task sends internal `SubmitBotCommand` back to RoomActor.
5. RoomActor validates bot command through the same core engine path.

Do not execute bot command by mutating state from outside actor.

## Anti-loop guard

Add:

```rust
const MAX_BOT_ACTIONS_PER_TICK: usize = 200;
```

If exceeded:

- log error;
- pause bot actions for room;
- do not crash server.

## Bot status messages

Do not implement AI chat yet.

Optional MVP statuses:

- Thinking;
- Played;
- DrawsCard;
- Unlucky.

These are public room events only if UI supports them.

## Tests

- bot can be added to room;
- bot user cannot authenticate;
- bot acts when current player;
- bot command goes through same validation;
- bot cannot leak deck to clients;
- delay task does not block actor;
- anti-loop guard works.

## Done criteria

- online room can include bots;
- bots play server-side;
- local bot config stays local;
- bot behavior does not bypass validation.
