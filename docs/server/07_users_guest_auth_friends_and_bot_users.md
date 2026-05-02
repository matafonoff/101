# Stage 07 — Users, Guest Auth, Friends, and Bot Users

## Goal

Implement user-related server functionality required for online play.

## Features

- guest auth;
- persistent human users;
- persistent bot users;
- user search;
- friend requests;
- friend list.

## Guest auth

MVP request:

```text
AuthRequest {
  device_id,
  preferred_username?,
  display_name?
}
```

Behavior:

1. Look up auth identity:

```text
provider = 'guest_device'
provider_subject = device_id
```

2. If exists, return existing user and create/refresh session.
3. If not exists, create user and auth identity.
4. Return `session_id`.

## Session

Session stored in runtime store:

```rust
pub struct RuntimeSession {
    pub session_id: SessionId,
    pub user_id: UserId,
    pub created_at: DateTime,
    pub expires_at: DateTime,
    pub active_room_id: Option<RoomId>,
}
```

## Bot users

Create seed service:

```rust
pub struct BotUserSeeder;
```

Seed several default bot profiles:

- `SiberianBot01`;
- `CardWolf`;
- `QueenHunter`;
- `LuckySeven`;
- `SpadeKing`.

Bot users:

- live in `users` table;
- `user_kind = bot`;
- cannot authenticate;
- can be seated in server rooms.

## User search

Search by:

- username exact;
- username prefix;
- display name prefix.

Requirements:

- minimum query length: 2;
- maximum limit: 20;
- do not return private auth identities.

## Friends

Implement:

- send friend request;
- accept/reject friend request;
- get friend list;
- incoming requests;
- outgoing requests.

Rules:

- cannot friend self;
- duplicate request returns existing state or conflict;
- if reverse pending request exists, accepting should create accepted friendship.

## Application services

Create in `game101-server-core`:

```rust
pub struct AuthService;
pub struct UserService;
pub struct FriendService;
pub struct BotUserService;
```

## Protocol handlers

Handle:

- `AuthRequest`;
- `SearchUsersRequest`;
- `SendFriendRequest`;
- `RespondFriendRequest`;
- `GetFriendsRequest`.

## Tests

- guest auth creates user;
- same device returns same user;
- session stored;
- bot users seeded idempotently;
- search works;
- cannot friend self;
- friend request lifecycle;
- duplicate friend request handled.

## Done criteria

- users persist;
- guest auth works;
- bot users exist;
- friends work;
- protobuf handlers return expected responses.
