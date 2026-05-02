# Stage 12 — Mobile Online Client and Tauri Bridge

## Goal

Add online client functionality to the Tauri Rust layer and expose it to Angular.

## Architecture

```text
Angular Online Stores
  ↓ Tauri invoke/events
Tauri Rust OnlineClient
  ↓
TransportSelector
  ↓
ZenohTransportAdapter
```

Angular must not import or know about zenoh.

## OnlineClient

Create in Tauri Rust side or shared client crate:

```rust
pub struct OnlineClient {
    transports: TransportSelector,
    session: RwLock<Option<OnlineSession>>,
    active_room_id: RwLock<Option<RoomId>>,
}
```

Methods:

```rust
pub async fn connect(&self, kind: TransportKind, options: ConnectOptions) -> Result<(), OnlineClientError>;
pub async fn disconnect(&self) -> Result<(), OnlineClientError>;
pub async fn auth_guest(&self, request: AuthRequestDto) -> Result<UserProfileDto, OnlineClientError>;
pub async fn create_room(&self, request: CreateRoomDto) -> Result<RoomSnapshotDto, OnlineClientError>;
pub async fn list_public_rooms(&self) -> Result<Vec<RoomListItemDto>, OnlineClientError>;
pub async fn join_room(&self, request: JoinRoomDto) -> Result<RoomSnapshotDto, OnlineClientError>;
pub async fn leave_room(&self) -> Result<(), OnlineClientError>;
pub async fn submit_game_command(&self, command: OnlineGameCommandDto) -> Result<(), OnlineClientError>;
pub async fn resume_session(&self) -> Result<ResumeSessionDto, OnlineClientError>;
```

## Tauri commands

Expose:

```rust
connect_online
 disconnect_online
auth_guest
create_online_room
list_public_rooms
join_online_room
leave_online_room
online_play_card
online_draw_card
online_end_turn
search_users
send_friend_request
respond_friend_request
get_friends
resume_online_session
```

## Tauri events

Emit to Angular:

```text
online-transport-event
online-room-snapshot
online-game-events
online-user-notification
online-error
```

## Subscriptions

When joining/subscribing to room:

- subscribe to `game101/v1/room/{room_id}/events`;
- decode envelopes;
- emit Angular event;
- on decode error emit `online-error`.

When authenticated:

- subscribe to `game101/v1/user/{user_id}/inbox`.

## Runtime channel selection

Expose UI/dev setting:

```text
Transport: Internet
```

Future disabled options:

```text
Bluetooth — not implemented
Local LAN — not implemented
```

No WebSocket option.

## Tests

- OnlineClient can use mock transport;
- auth request encoded and sent;
- room event subscription emits Tauri event;
- reconnect event emitted;
- local offline mode still compiles and works.

## Done criteria

- mobile Rust layer can connect through zenoh adapter;
- Angular can invoke online commands;
- Angular receives online events;
- local/offline mode remains independent.
