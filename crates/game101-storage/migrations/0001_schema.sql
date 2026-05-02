-- Consolidated schema — game101 full database schema.
--
-- All tables are created in foreign-key dependency order with their final
-- column set. This single file supersedes the original incremental migration
-- files (0001_users through 0009_rooms_activity_area).
--
-- For a fresh database: sqlx applies this file and the schema is ready.
-- For an existing database with previous incremental migrations applied:
-- drop and recreate the database (docker-compose down -v && docker-compose up)
-- or set GAME101_RUN_MIGRATIONS=false and manage migration manually.

-- ── Activity areas ────────────────────────────────────────────────────────────
-- Must be created before users and rooms reference it.

create table if not exists activity_areas (
  id           uuid        primary key,
  country_code text        not null,
  region_code  text        null,
  city_code    text        null,
  timezone     text        not null,
  display_name text        not null,
  granularity  text        not null check (granularity in ('country_timezone', 'region', 'city', 'metro')),
  created_at   timestamptz not null default now(),
  unique(country_code, region_code, city_code, timezone)
);

create index if not exists ix_activity_areas_country_timezone
  on activity_areas(country_code, timezone);

create index if not exists ix_activity_areas_country_region
  on activity_areas(country_code, region_code);

-- ActivityArea neighbor graph for cross-area room discovery ranking.
create table if not exists activity_area_neighbors (
  activity_area_id          uuid    not null references activity_areas(id) on delete cascade,
  neighbor_activity_area_id uuid    not null references activity_areas(id) on delete cascade,
  weight                    numeric not null default 1.0,
  reason                    text    not null,
  primary key(activity_area_id, neighbor_activity_area_id)
);

create index if not exists ix_activity_area_neighbors_neighbor
  on activity_area_neighbors(neighbor_activity_area_id);

-- ── Users ─────────────────────────────────────────────────────────────────────
-- Note: is_bot is derived from bot_users table, not stored here.

create table if not exists users (
  id              uuid        primary key,
  username        text        not null unique,
  display_name    text        not null,
  avatar_item_id  uuid        null,
  timezone        text        not null default 'UTC',
  last_login_at   timestamptz null,
  country_code    text        null,
  region_code     text        null,
  city_code       text        null,
  activity_area_id uuid       null references activity_areas(id),
  locale          text        null,
  created_at      timestamptz not null default now(),
  updated_at      timestamptz not null default now()
);

create index if not exists ix_users_activity_area
  on users(activity_area_id);

create index if not exists ix_users_country_region_timezone
  on users(country_code, region_code, timezone);

-- Ed25519 public keys used to sign ClientEnvelope messages.
create table if not exists user_device_keys (
  id           uuid        primary key,
  user_id      uuid        not null references users(id) on delete cascade,
  key_id       text        not null unique,
  public_key   bytea       not null,
  algorithm    text        not null check (algorithm in ('ed25519')),
  status       text        not null check (status in ('active', 'rotating', 'rotated', 'revoked')),
  created_at   timestamptz not null default now(),
  last_used_at timestamptz null,
  rotated_at   timestamptz null,
  revoked_at   timestamptz null
);

create index if not exists ix_user_device_keys_user_id on user_device_keys(user_id);
create index if not exists ix_user_device_keys_status  on user_device_keys(status);

-- OAuth / provider identities.
create table if not exists user_auth_identities (
  id               uuid        primary key,
  user_id          uuid        not null references users(id) on delete cascade,
  provider         text        not null,
  provider_subject text        not null,
  created_at       timestamptz not null default now(),
  unique (provider, provider_subject)
);

-- Bot users: a bot entry references a user row.
-- Bots are treated as ordinary users; this table tags them.
create table if not exists bot_users (
  user_id    uuid primary key references users(id) on delete cascade,
  difficulty text not null check (difficulty in ('dummy', 'intermediate', 'pro')),
  metadata   jsonb not null default '{}',
  created_at timestamptz not null default now()
);

-- Synthetic user profiles (internal metadata for orchestrator-controlled bots).
create table if not exists synthetic_user_profiles (
  user_id                uuid        primary key references users(id) on delete cascade,
  activity_profile       text        not null,
  bot_personality        text        not null,
  skill_level            text        not null,
  preferred_play_windows jsonb       not null default '[]'::jsonb,
  shard_key              text        not null,
  is_enabled             boolean     not null default true,
  created_at             timestamptz not null default now(),
  updated_at             timestamptz not null default now()
);

create index if not exists ix_synthetic_user_profiles_enabled
  on synthetic_user_profiles(is_enabled);

create index if not exists ix_synthetic_user_profiles_shard
  on synthetic_user_profiles(shard_key);

-- ── Social graph ──────────────────────────────────────────────────────────────

create table if not exists friendships (
  id           uuid        primary key,
  requester_id uuid        not null references users(id) on delete cascade,
  addressee_id uuid        not null references users(id) on delete cascade,
  status       text        not null check (status in ('pending', 'accepted', 'rejected', 'cancelled')),
  created_at   timestamptz not null default now(),
  updated_at   timestamptz not null default now(),
  unique (requester_id, addressee_id),
  check (requester_id <> addressee_id)
);

-- ── Rooms ─────────────────────────────────────────────────────────────────────

create table if not exists rooms (
  id                 uuid        primary key,
  owner_user_id      uuid        not null references users(id),
  title              text        not null,
  visibility         text        not null check (visibility in ('public', 'private')),
  max_players        int         not null check (max_players between 2 and 6),
  has_password       boolean     not null default false,
  password_hash      text        null,
  status             text        not null check (status in ('waiting', 'playing', 'finished', 'closed')),
  allow_spectators   boolean     not null default true,
  allow_mid_game_join boolean    not null default true,
  activity_area_id   uuid        null references activity_areas(id),
  country_code       text        null,
  region_code        text        null,
  city_code          text        null,
  timezone           text        null,
  created_at         timestamptz not null default now(),
  updated_at         timestamptz not null default now()
);

create index if not exists ix_rooms_visibility_status
  on rooms(visibility, status);

create index if not exists ix_rooms_activity_area_status
  on rooms(activity_area_id, status);

create index if not exists ix_rooms_country_status
  on rooms(country_code, status);

create index if not exists ix_rooms_visibility_status_activity_area
  on rooms(visibility, status, activity_area_id);

create table if not exists room_invites (
  id         uuid        primary key,
  room_id    uuid        not null references rooms(id) on delete cascade,
  token_hash text        not null unique,
  expires_at timestamptz null,
  created_at timestamptz not null default now()
);

-- ── Matches ───────────────────────────────────────────────────────────────────

create table if not exists matches (
  id          uuid        primary key,
  room_id     uuid        not null references rooms(id),
  started_at  timestamptz not null,
  finished_at timestamptz null,
  status      text        not null check (status in ('running', 'finished', 'abandoned'))
);

create table if not exists match_players (
  match_id    uuid    not null references matches(id) on delete cascade,
  user_id     uuid    not null references users(id),
  seat_index  int     not null,
  is_bot      boolean not null,
  final_place int     null,
  final_score int     null,
  primary key (match_id, user_id)
);

-- ── Statistics ────────────────────────────────────────────────────────────────

create table if not exists player_statistics (
  user_id           uuid   primary key references users(id) on delete cascade,
  games_played      bigint not null default 0,
  games_won         bigint not null default 0,
  rounds_played     bigint not null default 0,
  total_score_delta bigint not null default 0,
  updated_at        timestamptz not null default now()
);

-- ── Event journal ─────────────────────────────────────────────────────────────
-- Append-only log of all room events. Used for replay and audit; never sent
-- in full to clients (hidden-state policy from Stage 15).

create table if not exists room_event_journal (
  room_id       uuid    not null references rooms(id) on delete cascade,
  revision      bigint  not null,
  event_type    text    not null,
  event_payload bytea   not null,
  created_at    timestamptz not null default now(),
  primary key (room_id, revision)
);

-- ── Activity area schedules ───────────────────────────────────────────────────

-- Weekly activity schedule: 168 hourly weights as a JSONB array.
create table if not exists activity_area_schedules (
  id               uuid        primary key,
  activity_area_id uuid        not null references activity_areas(id) on delete cascade,
  version          int         not null,
  source           text        not null check (source in (
                     'default_peak_windows', 'real_user_statistics',
                     'ai_adjusted', 'manual_override')),
  hourly_weights   jsonb       not null,
  valid_from       timestamptz not null default now(),
  generated_at     timestamptz not null default now(),
  is_active        boolean     not null default true,
  unique(activity_area_id, version)
);

create index if not exists ix_activity_area_schedules_active
  on activity_area_schedules(activity_area_id, is_active);

-- Per-area / per-week-hour aggregated stats for schedule tuning.
create table if not exists activity_area_stats_hourly (
  id                                 uuid        primary key,
  activity_area_id                   uuid        not null references activity_areas(id) on delete cascade,
  bucket_date                        date        not null,
  week_hour                          int         not null check (week_hour >= 0 and week_hour < 168),
  active_real_users_avg              numeric     not null default 0,
  active_synthetic_users_avg         numeric     not null default 0,
  public_rooms_avg                   numeric     not null default 0,
  waiting_rooms_avg                  numeric     not null default 0,
  average_room_fill_rate             numeric     not null default 0,
  average_wait_time_to_start_seconds numeric     not null default 0,
  drop_off_rate                      numeric     not null default 0,
  games_started                      int         not null default 0,
  games_finished                     int         not null default 0,
  created_at                         timestamptz not null default now()
);

create index if not exists ix_activity_area_stats_hourly_area_week_hour
  on activity_area_stats_hourly(activity_area_id, week_hour);

create index if not exists ix_activity_area_stats_hourly_date
  on activity_area_stats_hourly(bucket_date);

-- Holiday dates per ActivityArea.
create table if not exists activity_area_holidays (
  id               uuid        primary key,
  activity_area_id uuid        not null references activity_areas(id) on delete cascade,
  holiday_date     date        not null,
  holiday_name     text        not null,
  source           text        not null,
  created_at       timestamptz not null default now(),
  unique(activity_area_id, holiday_date, holiday_name)
);

create index if not exists ix_activity_area_holidays_area_date
  on activity_area_holidays(activity_area_id, holiday_date);

-- Holiday-specific hourly-weight profiles.
create table if not exists activity_area_holiday_profiles (
  id               uuid        primary key,
  activity_area_id uuid        not null references activity_areas(id) on delete cascade,
  holiday_date     date        not null,
  holiday_name     text        not null,
  source           text        not null check (source in (
                     'default_peak_windows', 'real_user_statistics',
                     'ai_adjusted', 'manual_override')),
  hourly_weights   jsonb       not null,
  generated_at     timestamptz not null default now(),
  unique(activity_area_id, holiday_date)
);
