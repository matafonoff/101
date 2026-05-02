# Stage 09 — RoomActor and Server-Authoritative Game Runtime

## Goal

Implement online game runtime owned by the server.

Each active room is controlled by a `RoomActor`.

## RoomActor

Create in `game101-server-core`:

```rust
pub struct RoomActor {
    room_id: RoomId,
    node_id: String,
    revision: u64,
    room_state: RoomRuntimeState,
    game_state: Option<GameState>,
    rules: Rules,
    runtime_store: Arc<dyn RuntimeStateStore>,
    repositories: Arc<Repositories>,
    bot_service: Arc<BotService>,
}
```

## RoomRuntimeState

```rust
pub struct RoomRuntimeState {
    pub room_id: RoomId,
    pub phase: RoomPhase,
    pub participants: HashMap<UserId, ParticipantState>,
    pub spectators: HashSet<UserId>,
    pub current_match_id: Option<MatchId>,
}
```

## Actor commands

```rust
pub enum RoomActorCommand {
    Join { user_id: UserId, role: JoinRole, reply: oneshot::Sender<Result<RoomSnapshot, RoomError>> },
    Leave { user_id: UserId },
    StartGame { user_id: UserId, reply: oneshot::Sender<Result<RoomSnapshot, RoomError>> },
    SubmitGameCommand { user_id: UserId, command: GameCommandRequest, reply: oneshot::Sender<Result<(), RoomError>> },
    AddBot { requested_by: UserId, bot_user_id: UserId, reply: oneshot::Sender<Result<RoomSnapshot, RoomError>> },
    RemoveBot { requested_by: UserId, bot_user_id: UserId },
    Shutdown,
}
```

## Room ownership

Before starting actor:

1. Claim room via `RuntimeStateStore`.
2. Load snapshot if exists.
3. If no snapshot, initialize from DB room metadata/lobby.
4. Start lease renewal task.

If lease renewal fails:

- stop accepting commands;
- emit room unavailable event;
- shutdown actor.

## Start game

Rules:

- room phase must be waiting;
- only owner can start for MVP;
- active players count 2..6;
- bots count as players;
- server calls `game101-core::start_new_game`;
- create match row in DB;
- set phase playing;
- increment revision;
- save snapshot;
- publish room snapshot/event.

## Submit command

For every command:

1. Validate session/user.
2. Validate user is player, not spectator.
3. Validate game phase.
4. Convert protobuf command to `game101-core::GameCommand`.
5. Call core engine.
6. Apply events.
7. Convert internal events to public events.
8. Increment revision.
9. Save snapshot.
10. Publish `GameEventBatch`.
11. Schedule bot if next player is bot.

## Projection

Implement:

```rust
pub fn project_room_for_user(
    room_state: &RoomRuntimeState,
    game_state: Option<&GameState>,
    user_id: UserId,
) -> RoomSnapshot;
```

Rules:

- user sees own hand;
- other hands hidden;
- spectators see no hands;
- deck hidden;
- discard top visible;
- declared suit visible;
- player scores visible;
- card counts visible.

## Snapshot save

For MVP:

- save after every accepted command;
- save after start game;
- save after round transition;
- save after player join/leave if it affects active room.

## Tests

- actor claims room;
- actor starts game;
- actor rejects spectator game command;
- actor rejects out-of-turn command;
- actor accepts valid command;
- revision increments;
- projection hides other hands;
- snapshot saved after command;
- actor stops after lost claim.

## Done criteria

- server can run authoritative room game;
- clients receive projections only;
- hidden state does not leak;
- game rules remain in `game101-core`.
