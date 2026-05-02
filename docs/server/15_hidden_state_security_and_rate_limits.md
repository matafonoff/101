# Stage 15 — Hidden State Security and Rate Limits

## Goal

Prevent cheating and accidental hidden-state leakage.

## Hard rules

Client must never receive:

- deck order;
- other players' hands;
- RNG seed;
- full internal event journal;
- server bot internals;
- hidden drawn card identities for other players.

## Projection functions

Create explicit projection functions:

```rust
pub fn project_room_snapshot_for_user(
    runtime: &RoomRuntimeState,
    game_state: Option<&GameState>,
    user_id: UserId,
) -> RoomSnapshot;

pub fn project_public_game_event_for_user(
    event: &GameEvent,
    recipient_user_id: UserId,
) -> PublicGameEvent;
```

Never serialize `GameState` directly to protobuf response.

## Server-side validation

Validate:

- session exists;
- user is in room;
- user is active player;
- spectator cannot play;
- eliminated player cannot play;
- player owns card;
- it is player's turn;
- command is valid for phase;
- expected revision matches.

## Rate limits

Implement basic rate limits.

Scopes:

- auth;
- room creation;
- user search;
- friend request;
- game command;
- reconnect/resume.

Use:

- Redis-backed limiter in distributed mode;
- memory limiter in standalone mode.

## Logging

Log:

- invalid command attempts;
- repeated decode failures;
- room claim loss;
- suspicious rate limit hits;
- reconnect storms.

Do not log in production:

- deck;
- full hands;
- session IDs;
- passwords;
- invite raw tokens after creation.

## Tests

- spectator snapshot contains no hands;
- player A snapshot contains only A hand;
- player B drawn cards are count-only for A;
- invalid card ownership rejected;
- spectator command rejected;
- rate limiter blocks excessive friend requests;
- rate limiter blocks command spam.

## Done criteria

- no hidden-state leak in snapshots/events;
- rate limits exist;
- invalid commands rejected server-side.
