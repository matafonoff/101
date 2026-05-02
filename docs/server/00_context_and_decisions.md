# Game 101 Online — Context and Decisions

## Product goal

Extend the existing local-only Game 101 mobile project with online multiplayer.

Existing implementation:

- Rust `game101-core` with rules and scoring.
- Rust `game101-bots` for local/offline bots.
- Angular UI.
- Tauri 2 mobile shell.
- Local-only playable mode.

New goal:

- online rooms;
- server-authoritative gameplay;
- server-side bots;
- users;
- friends;
- PostgreSQL persistence;
- optional Redis runtime layer;
- protobuf binary protocol;
- `zenoh` as the online transport.

## Final transport decision

Use **zenoh** as the first online transport.

Do **not** add WebSocket as an online fallback in this roadmap.

Rationale:

- Both sides are Rust: Tauri Rust layer <-> Rust backend.
- We need pub/sub and query/reply, not HTTP-style request wrapping.
- We need reconnect/session handling at our protocol layer anyway.
- WebSocket would add an unnecessary session/messaging layer that duplicates what the transport/protocol architecture already models.
- `zenoh` provides pub/sub and query/reply primitives and is built around low-overhead data movement. Its official description calls it a pub/sub/query protocol and advertises a 5-byte wire overhead.

## Non-goal

Do not implement:

- WebSocket adapter;
- HTTP game API;
- REST gateway;
- Bluetooth transport;
- wallet/stakes;
- cosmetics shop;
- battle pass;
- referral program.

Bluetooth remains a future transport adapter, but not part of this implementation.

## Communication model

Use two communication styles over zenoh:

### Query/reply

For CRUD-like operations:

- auth/guest login;
- get profile;
- user search;
- friend operations;
- create room;
- list rooms;
- join/leave room;
- get room snapshot.

### Pub/sub

For live notifications:

- room events;
- game event batches;
- user inbox notifications;
- presence;
- reconnect/resume updates.

## Binary payload

Use protobuf for all payloads.

All protobuf messages are wrapped into envelopes:

- `ClientEnvelope`
- `ServerEnvelope`

## Online authority

The server owns:

- room state;
- online deck shuffle;
- online hands;
- online event journal;
- online bots;
- online game validation;
- online scoring.

The client owns:

- local offline mode;
- local bots for offline only;
- UI state;
- current online session metadata.

Never upload local bot internals to the server.

## Storage decisions

### PostgreSQL

Durable source for:

- users (including links to bot entrity if the user is bot-linked one);
- friendships;
- rooms metadata;
- matches;
- match players;
- statistics;
- future inventory/cosmetics/wallet.
- bot entry (should have it's level, some internal metadata like link to some GPT room. Will use it for simple GPT-powered communication in future)

### Redis, optional

Runtime coordination for:

- room actor ownership;
- active room snapshots;
- session runtime data;
- distributed pub/sub bridge if needed;
- locks/leases;
- rate limits.

### No Redis

If Redis is unavailable and config allows standalone mode:

- run single-node;
- use in-memory runtime state;
- no horizontal failover guarantee;
- still use PostgreSQL for durable entities.

## Horizontal scaling model

Each room is owned by exactly one backend instance at a time.

With Redis:

1. Instance claims room lease.
2. Instance runs room actor.
3. Room actor snapshots state after every accepted command.
4. If instance dies, lease expires.
5. Another instance may claim room.
6. New instance loads latest snapshot.
7. Clients reconnect and resume.

For MVP, snapshot after every accepted command. Optimize later with event streams.

## Room rules recap

- Public room: anyone can enter.
- Private room: invite link, optional password.
- Spectator mode supported.
- Eliminated player may remain as spectator.
- Public active room join as player is possible later with active player approval and score equal to max score in room.
- First online MVP may defer active-game join approval.
- Max 6 players at table.
- 36-card deck.

## Architecture

```text
Angular UI
  ↓
Tauri Commands / Events
  ↓
Rust OnlineClient
  ↓
TransportSelector
  ↓
ZenohTransportAdapter
  ↓ protobuf envelopes over zenoh
Rust Backend Gateway
  ↓
Application Services
  ↓
RoomActor / Game101 Core / Server Bots
  ↓
PostgreSQL + optional Redis
```

## Schema decisions

### users table: no `user_kind` column

The `users` table does **not** have a `user_kind` column (no `check ('human', 'bot')`).

Rationale: "is bot" is trivially computable by checking whether a row exists in the `bot_users`
table (a child table that also stores difficulty and `is_global`). Adding a redundant
`user_kind` column creates a consistency hazard (two sources of truth) and requires
migration work whenever the classification logic changes.

The `UserRecord` struct exposes `is_bot: bool` computed via a `LEFT JOIN bot_users` in all
SELECT queries.

### users table: `last_login_at` and `timezone`

Both fields are present on the `users` table:

- `last_login_at timestamptz null` — updated on every auth/session resume. Used to show
  bots as "online" (server sets it when a bot joins a match) and to display last-seen for
  human players.
- `timezone text not null default 'UTC'` — stored so the UI can localise timestamps without
  requiring the client to re-send it on every request.

## Running integration tests

Integration tests require PostgreSQL ≥ 16 and Redis 7 on `localhost`.

### Quick-start with Docker

```bash
docker run -d --name game101-pg \
  -e POSTGRES_PASSWORD=postgres -e POSTGRES_DB=game101_test \
  -p 5432:5432 postgres:17-alpine

docker run -d --name game101-redis \
  -p 6379:6379 redis:7-alpine
```

### Running the tests

```bash
# Repository integration tests (game101-storage)
DATABASE_URL=postgres://postgres:postgres@localhost/game101_test \
  cargo test -p game101-storage --test integration

# Server startup integration tests (game101-server)
DATABASE_URL=postgres://postgres:postgres@localhost/game101_test \
  cargo test -p game101-server --test startup
```

`sqlx::test` creates a **temporary database per test** (auto-migrated, auto-dropped), so
tests can run in parallel without stepping on each other.

The startup tests use the `DATABASE_URL` env var for Postgres and hit Redis on
`redis://127.0.0.1:6379` unless the test overrides the DSN. The Redis-absent tests
intentionally point at an unused port (19998/19999) so no real Redis is needed for them.

