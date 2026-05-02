# Stage 08 — Room and Lobby Service

## Goal

Implement room metadata, room creation, listing, joining, leaving, spectators, and private invite links.

No game runtime yet.

## Room settings

```rust
pub struct CreateRoomSettings {
    pub title: String,
    pub visibility: RoomVisibility,
    pub max_players: u8,
    pub password: Option<String>,
    pub allow_spectators: bool,
    pub allow_bots: bool,
}
```

Rules:

- `max_players` between 2 and 6;
- title length 3..64;
- private rooms require invite token for join;
- password optional;
- password stored as hash only.

## Room participant roles

```rust
pub enum RoomParticipantRole {
    Owner,
    Player,
    Spectator,
}
```

## In-memory active room membership

Room metadata is in PostgreSQL.

Active participants should be runtime state managed by room actor or room service.

For this stage, implement a simple runtime lobby state:

```rust
pub struct ActiveRoomLobbyState {
    pub room_id: RoomId,
    pub players: Vec<UserId>,
    pub spectators: Vec<UserId>,
}
```

Later RoomActor owns this.

## Public rooms

List only:

- visibility public;
- status waiting or playing;
- not closed.

## Private rooms

Join by:

- invite token;
- optional password.

Store invite token hash in DB.

Return plain invite token only when created.

## Join behavior

Waiting room:

- if player seat available, join as player;
- otherwise spectator if allowed.

Playing room:

- join as spectator for MVP.
- active-game player join with max-score rule is deferred to a later stage.

## Leave behavior

- if spectator leaves, remove spectator;
- if player leaves before game started, remove player;
- if player leaves during game, mark disconnected for later reconnect handling.

## Protocol handlers

Implement:

- CreateRoomRequest;
- ListPublicRoomsRequest;
- JoinRoomRequest;
- LeaveRoomRequest;
- SubscribeRoomRequest.

## Tests

- create public room;
- create private room;
- public room appears in list;
- private room does not appear in list;
- join public room;
- reject private room without invite;
- join private room with invite;
- max player limit enforced;
- full room allows spectator if enabled.

## Done criteria

- room CRUD/lobby works;
- spectators exist;
- private invite works;
- no game logic yet.
