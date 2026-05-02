# Stage 11 — Zenoh Gateway Handlers

## Goal

Implement backend request dispatch and pub/sub publishing over zenoh.

## Gateway

Create in `apps/game101-server`:

```rust
pub struct ZenohGateway {
    node_id: String,
    session: zenoh::Session,
    application: Arc<Application>,
}
```

## Key expressions

Use:

```text
game101/v1/rpc/{node_id}
game101/v1/room/{room_id}/events
game101/v1/user/{user_id}/inbox
game101/v1/health/{node_id}
```

## Request handling

Declare queryable on:

```text
game101/v1/rpc/{node_id}
```

For every request:

1. Decode bytes as `ClientEnvelope`.
2. Validate `request_id`.
3. Dispatch to application service.
4. Encode `ServerEnvelope`.
5. Reply.

## Dispatch table

Handle:

- AuthRequest;
- SearchUsersRequest;
- SendFriendRequest;
- RespondFriendRequest;
- GetFriendsRequest;
- CreateRoomRequest;
- ListPublicRoomsRequest;
- JoinRoomRequest;
- LeaveRoomRequest;
- SubscribeRoomRequest;
- GameCommandRequest;
- HeartbeatRequest;
- ResumeSessionRequest.

## Publishing

RoomActor publishes:

```text
game101/v1/room/{room_id}/events
```

User notifications publish:

```text
game101/v1/user/{user_id}/inbox
```

## Error handling

On domain errors:

- map to `ErrorResponse`;
- keep `request_id`;
- set `retryable` correctly.

On decode errors:

- log error;
- if request cannot be decoded, reply with generic decode error if possible;
- otherwise ignore.

## Heartbeat

Implement:

```text
HeartbeatRequest -> HeartbeatResponse
```

Include server time.

## Health query

Declare queryable on:

```text
game101/v1/health/{node_id}
```

Return health status protobuf or JSON bytes if health proto is not yet defined.

Prefer protobuf.

## Tests

Use mock application.

- decode/dispatch auth;
- dispatch invalid payload returns error;
- room event publish uses correct key;
- user notification publish uses correct key;
- request_id preserved.

## Done criteria

- zenoh gateway receives requests;
- replies with protobuf envelopes;
- publishes room/user events;
- no WebSocket/HTTP gateway added.
