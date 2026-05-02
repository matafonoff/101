# Stage 05 — PostgreSQL Schema and Repositories

## Goal

Implement durable PostgreSQL storage.

## Crate

Work in:

```text
/crates/game101-storage
/crates/game101-server-core
```

Use repository traits in `game101-server-core` and SQLx implementations in `game101-storage`.

## Tables

### users

```sql
create table users (
  id uuid primary key,
  username text not null unique,
  display_name text not null,
  user_kind text not null check (user_kind in ('human', 'bot')),
  avatar_item_id uuid null,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);
```
user_kind text not null check (user_kind in ('human', 'bot')) нам не нужен - на бэке мы это можем вычислять легко через табицу ботов (bot entry), в которой настройки бота, привязанного к пользователю.
В случае внесения изменений - запмнить это в 00_context_and_decisions и использовать в последующем

еще нужно иметь время последнего входа пользователя и его timezone. Для бота - будем на основании этого выводить его в "онлайн", ну а остальным - просто показывать

### user_auth_identities

```sql
create table user_auth_identities (
  id uuid primary key,
  user_id uuid not null references users(id) on delete cascade,
  provider text not null,
  provider_subject text not null,
  created_at timestamptz not null default now(),
  unique(provider, provider_subject)
);
```

### friendships

```sql
create table friendships (
  id uuid primary key,
  requester_id uuid not null references users(id) on delete cascade,
  addressee_id uuid not null references users(id) on delete cascade,
  status text not null check (status in ('pending', 'accepted', 'rejected', 'cancelled')),
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  unique(requester_id, addressee_id),
  check (requester_id <> addressee_id)
);
```

### rooms

```sql
create table rooms (
  id uuid primary key,
  owner_user_id uuid not null references users(id),
  title text not null,
  visibility text not null check (visibility in ('public', 'private')),
  max_players int not null check (max_players between 2 and 6),
  has_password boolean not null default false,
  password_hash text null,
  status text not null check (status in ('waiting', 'playing', 'finished', 'closed')),
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);
```

### room_invites

```sql
create table room_invites (
  id uuid primary key,
  room_id uuid not null references rooms(id) on delete cascade,
  token_hash text not null unique,
  expires_at timestamptz null,
  created_at timestamptz not null default now()
);
```

### matches

```sql
create table matches (
  id uuid primary key,
  room_id uuid not null references rooms(id),
  started_at timestamptz not null,
  finished_at timestamptz null,
  status text not null check (status in ('running', 'finished', 'abandoned'))
);
```

### match_players

```sql
create table match_players (
  match_id uuid not null references matches(id) on delete cascade,
  user_id uuid not null references users(id),
  seat_index int not null,
  is_bot boolean not null,
  final_place int null,
  final_score int null,
  primary key(match_id, user_id)
);
```

### player_statistics

```sql
create table player_statistics (
  user_id uuid primary key references users(id) on delete cascade,
  games_played bigint not null default 0,
  games_won bigint not null default 0,
  rounds_played bigint not null default 0,
  total_score_delta bigint not null default 0,
  updated_at timestamptz not null default now()
);
```

### room_event_journal

```sql
create table room_event_journal (
  room_id uuid not null references rooms(id) on delete cascade,
  revision bigint not null,
  event_type text not null,
  event_payload bytea not null,
  created_at timestamptz not null default now(),
  primary key(room_id, revision)
);
```

## Repository traits

In `game101-server-core`:

```rust
#[async_trait]
pub trait UserRepository: Send + Sync { ... }

#[async_trait]
pub trait FriendRepository: Send + Sync { ... }

#[async_trait]
pub trait RoomRepository: Send + Sync { ... }

#[async_trait]
pub trait MatchRepository: Send + Sync { ... }

#[async_trait]
pub trait StatisticsRepository: Send + Sync { ... }
```

## Required methods

UserRepository:

- `create_guest_user`;
- `create_bot_user`;
- `get_by_id`;
- `get_by_auth_identity`;
- `search`;
- `update_profile`.

FriendRepository:

- `send_request`;
- `respond_request`;
- `list_friends`;
- `list_incoming_requests`;
- `list_outgoing_requests`.

RoomRepository:

- `create_room`;
- `get_room`;
- `list_public_rooms`;
- `update_room_status`;
- `create_invite`;
- `find_invite_by_hash`.

MatchRepository:

- `create_match`;
- `finish_match`;
- `save_match_players`.

StatisticsRepository:

- `apply_match_result`.

## Tests

Use integration tests with test DB or SQLx offline mode.

Test:

- migration applies;
- user create/search;
- bot user create;
- auth identity lookup;
- friendship lifecycle;
- public/private room listing;
- invite token lookup;
- match result saving;
- statistics update.

## Done criteria

- migrations compile/apply;
- repository traits exist;
- PostgreSQL implementations exist;
- repository tests pass or are prepared behind integration feature.
