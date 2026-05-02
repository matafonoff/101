# Stage 10.5 — Synthetic User Orchestrator, Activity Areas, and Regional Room Discovery

## Placement in roadmap

Insert this stage between:

```text
10_server_side_bots.md
10_5_synthetic_user_orchestrator.md   <-- this file
11_zenoh_gateway_handlers.md
```

## Goal

Create a separate backend microservice that manages **synthetic users** as ordinary users of the system.

Synthetic users must:

- go online by regional schedules;
- appear in user search as online users;
- join public rooms when rooms need players;
- create public rooms when there are not enough active public rooms;
- join as spectators for crowd simulation;
- leave dead/empty rooms naturally;
- play through the same public server APIs as real users;
- never expose synthetic/bot nature through public UI/API;
- be distributed across orchestrator instances.

This service is not a room actor and must not mutate game state directly.

It controls users through normal backend APIs:

```text
Auth/Resume
ListRooms
CreateRoom
JoinRoom
SubscribeRoom
GameCommand
LeaveRoom
Heartbeat
```

## Naming

Use:

```text
SyntheticUserOrchestrator
```

Do not name this service `BotPresenceScheduler`.

Reason:

```text
The service controls full lifecycle of synthetic ordinary users, not just bot presence.
```

---

# 1. Core principles

## 1.1 Synthetic user is an ordinary user externally

For public APIs and UI:

```text
synthetic user == ordinary user
```

Do not expose:

```text
is_bot
is_synthetic
user_kind = bot
synthetic profile
bot personality
orchestrator ownership
```

This information is internal only.

## 1.2 One user = one room

Hard rule:

```text
one user can be in at most one room at a time
```

Applies to:

- real players;
- real spectators;
- synthetic players;
- synthetic spectators.

Before joining any room:

```text
check user_current_room
```

If user is already in a room:

- reject join for real users;
- for synthetic users, transition through `LeavingRoom` first.

## 1.3 Orchestrator uses public backend API

The orchestrator must not:

- directly mutate `RoomActor`;
- directly mutate `GameState`;
- bypass room validation;
- bypass game command validation.

Every synthetic action must go through the same APIs as real users.


## 1.4 Unified domain model

Synthetic users, real users, players, spectators, rooms, presence and room discovery must use the same core domain model as the main system.

This stage must not introduce a parallel set of entities such as:

```text
SyntheticRoom
SyntheticPresence
SyntheticUserRoom
BotRoom
BotPresence
BotUser
```

Instead, synthetic behavior is represented by ordinary system entities plus internal metadata.

Use existing/main entities:

```text
users
rooms
room_participants
presence
friend/search visibility where applicable
room discovery
game runtime
```

Synthetic-specific data must be stored only as internal extension metadata:

```text
synthetic_user_profiles
orchestrator leases
orchestrator runtime state
activity schedules
activity statistics
```

The public domain remains unified:

```text
User      = real user or synthetic user
Room      = ordinary room
Player    = ordinary room participant with player role
Spectator = ordinary room participant with spectator role
Presence  = ordinary user presence
```

Synthetic users must join rooms through the same `RoomService` API as real users.

Synthetic users must play through the same `RoomActor` and `GameCommand` flow as real users.

Synthetic users must appear in room/user/search/presence flows only as ordinary users, unless an internal admin/debug endpoint explicitly requests synthetic metadata.

### Rule

If an implementation needs a synthetic-specific table or structure, it must be metadata or orchestration-only.

Allowed:

```text
synthetic_user_profiles
synthetic_user_leases
activity_area_schedules
activity_area_stats_hourly
```

Not allowed:

```text
synthetic_rooms
bot_rooms
synthetic_room_participants
bot_presence
```

### Reason

The orchestrator must simulate ordinary user behavior, not create a second game system.

This keeps:

- room logic unified;
- game validation unified;
- presence unified;
- search unified;
- analytics consistent;
- future monetization/rating/moderation easier to apply.

Key principle:

```text
Synthetic users are ordinary users with internal orchestration metadata.
```

---

# 2. ActivityArea model

## 2.1 Why ActivityArea exists

Country-level schedules are not precise enough.

Example:

```text
Russia has many timezones:
- Kaliningrad
- Moscow
- Novosibirsk
- Vladivostok
```

A single country-level activity schedule would smear morning/evening activity across half a day.

Therefore use:

```text
ActivityArea = country + region/city/metro + timezone
```

ActivityArea is the common axis for:

```text
1. synthetic user schedules
2. room discovery / matchmaking
3. regional analytics
```

## 2.2 ActivityArea examples

```text
RU-NVS / Novosibirsk Oblast / Asia/Novosibirsk
RU-MOW / Moscow / Europe/Moscow
RU-KGD / Kaliningrad / Europe/Kaliningrad
RU-PRI / Primorsky Krai / Asia/Vladivostok
TR-34 / Istanbul / Europe/Istanbul
US-CA-LA / Los Angeles Metro / America/Los_Angeles
```

ActivityArea may represent:

- country + timezone;
- region;
- city;
- metro area.

## 2.3 User fields

Every user, real or synthetic, must have:

```text
country_code
region_code
city_code nullable
timezone
activity_area_id
locale
```

Fallback selection:

```text
1. If city_code exists -> city/metro ActivityArea
2. Else if region_code exists -> region ActivityArea
3. Else if country + timezone exists -> country_timezone ActivityArea
4. Else if timezone exists -> GLOBAL/timezone ActivityArea
5. Else -> UTC/default ActivityArea
```

## 2.4 SQL: activity_areas

Create migration:

```sql
create table activity_areas (
  id uuid primary key,
  country_code text not null,
  region_code text null,
  city_code text null,
  timezone text not null,
  display_name text not null,
  granularity text not null check (granularity in ('country_timezone', 'region', 'city', 'metro')),
  created_at timestamptz not null default now(),
  unique(country_code, region_code, city_code, timezone)
);

create index ix_activity_areas_country_timezone
  on activity_areas(country_code, timezone);

create index ix_activity_areas_country_region
  on activity_areas(country_code, region_code);
```

## 2.5 SQL: users extension

Add to users:

```sql
alter table users
  add column country_code text null,
  add column region_code text null,
  add column city_code text null,
  add column timezone text not null default 'UTC',
  add column activity_area_id uuid null references activity_areas(id),
  add column locale text null;

create index ix_users_activity_area
  on users(activity_area_id);

create index ix_users_country_region_timezone
  on users(country_code, region_code, timezone);
```

---

# 3. Activity schedules

## 3.1 Schedule format

Each ActivityArea has a weekly activity schedule:

```text
7 days × 24 hours = 168 hourly buckets
```

Index:

```text
week_hour = weekday_index * 24 + local_hour
```

Where:

```text
Monday 00:00 = 0
Sunday 23:00 = 167
```

Store as hourly weights:

```text
hourly_weights: [f32; 168]
```

## 3.2 Rust model

```rust
pub struct ActivityAreaSchedule {
    pub activity_area_id: ActivityAreaId,
    pub country_code: String,
    pub region_code: Option<String>,
    pub city_code: Option<String>,
    pub timezone: String,
    pub version: u32,
    pub hourly_weights: [f32; 168],
    pub source: ActivityScheduleSource,
    pub valid_from: DateTime<Utc>,
    pub generated_at: DateTime<Utc>,
}

pub enum ActivityScheduleSource {
    DefaultPeakWindows,
    RealUserStatistics,
    AiAdjusted,
    ManualOverride,
}
```

## 3.3 Default schedule generation

If strong statistics do not exist yet, generate `hourly_weights` from default peak windows.

Default peak windows in local time:

```text
07:00–09:00   before work
12:00–14:00   lunch, unless ActivityArea override exists
15:00–17:30   between lunch and leaving work
17:30–20:00   after work / commute
21:00–00:00   evening before sleep
other hours   30% of normal activity
weekends      higher multiplier
```

Important:

```text
The final persisted format is still 168 hourly weights, not raw windows.
```

This allows:

- drawing weekly activity graphs;
- comparing actual stats with expected weights;
- AI adjustment once per week;
- manual overrides.

## 3.4 Schedule jitter

Synthetic users must not appear exactly at schedule boundaries.

Apply jitter:

```text
activity window start ± 30 minutes
activity window end ± 30 minutes
```

Config:

```rust
pub activity_window_jitter_minutes: i64 // default 30
```

## 3.5 SQL: activity_area_schedules

```sql
create table activity_area_schedules (
  id uuid primary key,
  activity_area_id uuid not null references activity_areas(id) on delete cascade,
  version int not null,
  source text not null check (source in ('default_peak_windows', 'real_user_statistics', 'ai_adjusted', 'manual_override')),
  hourly_weights jsonb not null,
  valid_from timestamptz not null default now(),
  generated_at timestamptz not null default now(),
  is_active boolean not null default true,
  unique(activity_area_id, version)
);

create index ix_activity_area_schedules_active
  on activity_area_schedules(activity_area_id, is_active);
```

---

# 4. Activity statistics

## 4.1 Goal

Collect real activity data by ActivityArea and local week-hour.

Use this later to tune synthetic user schedules.

## 4.2 Metrics to collect

For each ActivityArea/hour bucket:

```text
active_real_users_avg
active_synthetic_users_avg
public_rooms_avg
waiting_rooms_avg
average_room_fill_rate
average_wait_time_to_start_seconds
drop_off_rate
games_started
games_finished
```

## 4.3 Rust model

```rust
pub struct ActivityAreaStatsBucket {
    pub activity_area_id: ActivityAreaId,
    pub bucket_date: NaiveDate,
    pub week_hour: u16,
    pub active_real_users_avg: f32,
    pub active_synthetic_users_avg: f32,
    pub public_rooms_avg: f32,
    pub waiting_rooms_avg: f32,
    pub average_room_fill_rate: f32,
    pub average_wait_time_to_start_seconds: f32,
    pub drop_off_rate: f32,
    pub games_started: u32,
    pub games_finished: u32,
}
```

## 4.4 SQL: activity_area_stats_hourly

```sql
create table activity_area_stats_hourly (
  id uuid primary key,
  activity_area_id uuid not null references activity_areas(id) on delete cascade,
  bucket_date date not null,
  week_hour int not null check (week_hour >= 0 and week_hour < 168),
  active_real_users_avg numeric not null default 0,
  active_synthetic_users_avg numeric not null default 0,
  public_rooms_avg numeric not null default 0,
  waiting_rooms_avg numeric not null default 0,
  average_room_fill_rate numeric not null default 0,
  average_wait_time_to_start_seconds numeric not null default 0,
  drop_off_rate numeric not null default 0,
  games_started int not null default 0,
  games_finished int not null default 0,
  created_at timestamptz not null default now()
);

create index ix_activity_area_stats_hourly_area_week_hour
  on activity_area_stats_hourly(activity_area_id, week_hour);

create index ix_activity_area_stats_hourly_date
  on activity_area_stats_hourly(bucket_date);
```

## 4.5 Weekly schedule adjustment hook

Add a future-ready service:

```rust
pub trait ActivityScheduleAdjuster {
    async fn adjust_weekly_schedule(
        &self,
        activity_area_id: ActivityAreaId,
    ) -> Result<ActivityAreaSchedule, ActivityScheduleError>;
}
```

MVP can use simple smoothing:

```text
new_weight = 0.7 * previous_weight + 0.3 * normalized_real_activity
```

Later replace with AI-assisted adjustment.

---

# 5. Holidays and special days

## 5.1 Why holidays are separate

Holidays can heavily change activity.

Do not mix holiday statistics directly into regular weekly schedule.

## 5.2 Holiday logic

If today is a holiday in the user's ActivityArea:

```text
use holiday profile
```

If no holiday profile exists:

```text
use regular schedule
but store stats separately from ordinary weekday/weekend stats
```

## 5.3 SQL: activity_area_holidays

```sql
create table activity_area_holidays (
  id uuid primary key,
  activity_area_id uuid not null references activity_areas(id) on delete cascade,
  holiday_date date not null,
  holiday_name text not null,
  source text not null,
  created_at timestamptz not null default now(),
  unique(activity_area_id, holiday_date, holiday_name)
);

create index ix_activity_area_holidays_area_date
  on activity_area_holidays(activity_area_id, holiday_date);
```

## 5.4 SQL: activity_area_holiday_profiles

```sql
create table activity_area_holiday_profiles (
  id uuid primary key,
  activity_area_id uuid not null references activity_areas(id) on delete cascade,
  holiday_date date not null,
  holiday_name text not null,
  source text not null check (source in ('default_peak_windows', 'real_user_statistics', 'ai_adjusted', 'manual_override')),
  hourly_weights jsonb not null,
  generated_at timestamptz not null default now(),
  unique(activity_area_id, holiday_date)
);
```

## 5.5 Holiday stats rule

Holiday activity should be stored separately or marked as holiday-influenced.

Do not let a public holiday distort normal weekly behavior.

---

# 6. Synthetic user profiles

## 6.1 SQL: synthetic_user_profiles

```sql
create table synthetic_user_profiles (
  user_id uuid primary key references users(id) on delete cascade,
  activity_profile text not null,
  bot_personality text not null,
  skill_level text not null,
  preferred_play_windows jsonb not null default '[]'::jsonb,
  shard_key text not null,
  is_enabled boolean not null default true,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);

create index ix_synthetic_user_profiles_enabled
  on synthetic_user_profiles(is_enabled);

create index ix_synthetic_user_profiles_shard
  on synthetic_user_profiles(shard_key);
```

## 6.2 Synthetic profile fields

Each synthetic user must have:

```text
activity_area_id
timezone
country_code
region_code
city_code nullable
activity_profile
bot_personality
skill_level
preferred_play_windows
```

Public user API must not expose `synthetic_user_profiles`.

---

# 7. Presence model

## 7.1 Presence statuses

```rust
pub enum PresenceStatus {
    Offline,
    Online,
    SearchingRoom,
    InRoom,
    Playing,
    Spectating,
}
```

## 7.2 Presence source

```rust
pub enum PresenceSource {
    RealSession,
    SyntheticOrchestrator,
}
```

## 7.3 Presence storage

Redis-first:

```text
game101:presence:user:{user_id}
game101:presence:activity_area:{activity_area_id}:real_count
game101:presence:activity_area:{activity_area_id}:synthetic_count
```

Standalone mode:

```text
in-memory presence store
```

## 7.4 Synthetic presence

Synthetic users can be online without playing.

About 10% of regional synthetic users should be online by schedule to make user search feel alive.

```text
scheduled_presence_pool = ceil(total_synthetic_users_for_activity_area * 0.10)
```

Use config bounds:

```text
min_scheduled_presence_users_per_activity_area
max_scheduled_presence_users_per_activity_area
```

---

# 8. Synthetic online target

## 8.1 Target calculation

Synthetic users are split into:

```text
scheduled presence pool
demand-driven play pool
```

Minimum target:

```text
active_synthetic_users >= ceil(active_real_users * 1.5)
```

But this is a lower bound, not a cap.

Final target per ActivityArea:

```text
base_target = ceil(active_real_users(area) * 1.5)

presence_target = scheduled_presence_target(area, local_time)

room_pressure_target = function(
  empty_public_rooms,
  waiting_public_rooms,
  active_public_rooms_with_free_seats,
  average_fill_rate,
  average_wait_time_to_start
)

target = max(base_target, presence_target, room_pressure_target)
```

## 8.2 Smooth ramping

Do not instantly bring hundreds of users online.

Use:

```text
max_new_users_online_per_tick
max_users_offline_per_tick
```

---

# 9. Room model additions

## 9.1 Room ActivityArea

Rooms must have:

```text
activity_area_id
country_code
region_code
city_code nullable
timezone
```

MVP:

```text
room.activity_area_id = owner.activity_area_id
```

Later:

```text
recalculate by majority real players
```

## 9.2 SQL: rooms extension

```sql
alter table rooms
  add column activity_area_id uuid null references activity_areas(id),
  add column country_code text null,
  add column region_code text null,
  add column city_code text null,
  add column timezone text null,
  add column allow_mid_game_join boolean not null default true;

create index ix_rooms_activity_area_status
  on rooms(activity_area_id, status);

create index ix_rooms_country_status
  on rooms(country_code, status);

create index ix_rooms_visibility_status_activity_area
  on rooms(visibility, status, activity_area_id);
```

There must be no `allow_bots` setting.

---

# 10. Room discovery and regional sorting

## 10.1 Goal

Users should usually see and join rooms from their own ActivityArea, but sometimes see other rooms for variety.

Example:

```text
Novosibirsk users should often play with Novosibirsk users,
but sometimes see Tomsk/Kemerovo/Moscow/global rooms.
```

## 10.2 Weighted ranking

Public room discovery must rank rooms by score.

Suggested weights:

```text
same_activity_area:       +100
neighbor_activity_area:   +60
same_country:             +40
same_language:            +30
has_real_players:         +25
waiting_for_players:      +20
good_fill_rate:           +15
random_exploration:       +0..20
```

Do not hard-filter by ActivityArea unless explicitly requested.

## 10.3 Exploration

Config:

```rust
pub struct RoomDiscoveryConfig {
    pub same_activity_area_weight: f32,
    pub neighbor_activity_area_weight: f32,
    pub same_country_weight: f32,
    pub same_language_weight: f32,
    pub real_players_weight: f32,
    pub waiting_room_weight: f32,
    pub good_fill_rate_weight: f32,
    pub random_exploration_weight: f32,
    pub cross_area_exploration_ratio: f32,
}
```

Default:

```text
cross_area_exploration_ratio = 0.10..0.20
```

## 10.4 ActivityArea neighbors

Create:

```sql
create table activity_area_neighbors (
  activity_area_id uuid not null references activity_areas(id) on delete cascade,
  neighbor_activity_area_id uuid not null references activity_areas(id) on delete cascade,
  weight numeric not null default 1.0,
  reason text not null,
  primary key(activity_area_id, neighbor_activity_area_id)
);

create index ix_activity_area_neighbors_neighbor
  on activity_area_neighbors(neighbor_activity_area_id);
```

MVP neighbor generation:

```text
same timezone
same country
manual seed
```

Examples:

```text
Novosibirsk <-> Tomsk
Novosibirsk <-> Kemerovo
Novosibirsk <-> Krasnoyarsk
Moscow <-> Saint Petersburg
```

## 10.5 Synthetic users use the same discovery

Synthetic users must use the same room discovery/ranking path, with orchestrator goals layered on top:

```text
1. own ActivityArea rooms
2. neighbor ActivityArea rooms
3. underfilled rooms
4. cross-area exploration
5. room creation if needed
```

---

# 11. Joining waiting public rooms

## 11.1 Real-owned public waiting rooms

If a public room is waiting for players:

```text
after 30 sec ± 15 sec add one synthetic user
then repeat after 30 sec ± 15 sec
```

Equivalent:

```text
delay = random(15..45 seconds)
```

Conditions:

```text
room.visibility == public
room.has_free_seat == true
user is not already in another room
```

No `allow_bots` check exists.

## 11.2 Room waiting state

```rust
pub struct RoomWaitingState {
    pub room_id: RoomId,
    pub waiting_since: DateTime<Utc>,
    pub last_human_joined_at: Option<DateTime<Utc>>,
    pub last_synthetic_joined_at: Option<DateTime<Utc>>,
    pub next_synthetic_join_not_before: DateTime<Utc>,
}
```

When public waiting room is created:

```text
next_synthetic_join_not_before = now + random(15..45 sec)
```

After synthetic join:

```text
next_synthetic_join_not_before = now + random(15..45 sec)
```

---

# 12. Joining active public games

Synthetic user may join active public game if:

```text
- room.visibility == public
- room.has_free_seat == true
- room.allow_mid_game_join == true
- max current score <= 75
- no player is eliminated
- synthetic user is not in another room
- new player joins with score = max current score
```

If any player is already eliminated:

```text
do not join
```

---

# 13. Synthetic-owned rooms

## 13.1 When to create

Synthetic users may create public rooms when:

```text
- not enough public rooms exist in ActivityArea
- not enough waiting rooms exist
- too few real-owned rooms exist
- regional activity target is not reached
- free synthetic users exist
```

MVP:

```text
synthetic-owned rooms are allowed
but must be carefully rate limited
```

## 13.2 Synthetic-only delay multiplier

If a room has no real users:

```text
normal_delay = random(15..45 sec)
synthetic_only_delay = normal_delay * 3
```

Effective delay:

```text
45..135 seconds
```

Reason:

```text
synthetic-only rooms must not instantly fill with fake users
```

If a real user joins:

```text
switch back to normal delay: 15..45 sec
```

## 13.3 Full synthetic-only room

If all seats are filled and there is no real user:

```text
do not start game
close room
```

Before/while closing, synthetic users may leave short status-like messages if room status feed exists.

Examples:

```text
"скучно"
"ну и тухло же тут у вас"
"смысл тупо сидеть?"
"зачем собирались, если играть никто не собирается?"
```

For MVP, messages may be omitted if status feed is not implemented.

## 13.4 Leaving empty/dead synthetic room

If synthetic users are waiting in a room without real users:

```text
wait 30..60 seconds
then leave silently or with short status phrase
```

---

# 14. Synthetic spectators

## 14.1 Goal

Synthetic users may join rooms as spectators for crowd simulation.

They make rooms look more alive.

## 14.2 Spectator behavior

Synthetic user can be:

```text
player
spectator
```

Spectator synthetic users:

- do not see hidden cards beyond normal spectator permissions;
- count as room participants for cleanup;
- may leave after room/game ends;
- may be used to increase perceived activity.

## 14.3 Leaving after game end

After game ends:

```text
synthetic users leave 5..10 seconds after game end
```

This applies to:

- synthetic players;
- synthetic spectators.

They may leave:

- silently;
- or with a short status phrase if implemented.

Examples:

```text
"норм катка"
"ну такое"
"ещё одну?"
"скучно стало"
```

For MVP, implement delay first, messages later.

---

# 15. Closed room cleanup

A closed room is removed from runtime only when the last participant leaves.

Participants include:

```text
players
spectators
synthetic players
synthetic spectators
```

Rule:

```text
room.status == closed
AND active_players_count == 0
AND spectators_count == 0
→ remove room runtime
→ hide from public list
→ keep archived metadata in PostgreSQL if needed
```

For MVP:

```text
delete runtime state
keep PostgreSQL metadata with status = closed
do not show in public list
```

---

# 16. Distributed orchestrator

## 16.1 Service model

This is a separate microservice:

```text
synthetic-user-orchestrator
```

It can run multiple instances:

```text
synthetic-user-orchestrator-1
synthetic-user-orchestrator-2
synthetic-user-orchestrator-3
```

Each instance owns part of synthetic users.

## 16.2 Ownership leases

Redis mode:

```text
game101:synthetic_user:{user_id}:owner = orchestrator_instance_id
TTL = 30..60 sec
```

Only the lease owner may control the synthetic user.

Standalone mode:

```text
in-memory leases
```

## 16.3 Failure behavior

If orchestrator instance dies:

```text
- its synthetic users stop heartbeat
- presence expires
- room service sees disconnect
- room actor handles them as ordinary disconnected users
- after lease TTL, another orchestrator can claim them
```

## 16.4 Sharding

MVP:

```text
Redis leases per synthetic user
```

Later:

```text
consistent hashing by user_id / activity_area_id / shard_key
```

---

# 17. Synthetic user state machine

```text
Offline
GoingOnline
OnlineIdle
SearchingRoom
CreatingRoom
JoiningRoom
WaitingInRoom
Playing
Spectating
LeavingRoom
GoingOffline
```

State transitions must be explicit.

Do not issue room/game actions from ambiguous states.

---

# 18. Configuration

```rust
pub struct SyntheticUserOrchestratorConfig {
    pub enabled: bool,
    pub instance_id: String,

    pub tick_interval_seconds: u64,

    pub scheduled_presence_ratio: f32, // default 0.10
    pub real_to_synthetic_min_ratio: f32, // default 1.5

    pub min_scheduled_presence_per_activity_area: usize,
    pub max_scheduled_presence_per_activity_area: usize,

    pub min_synthetic_online: usize,
    pub max_synthetic_online: usize,
    pub max_synthetic_online_per_activity_area: usize,

    pub max_users_claimed_per_instance: usize,
    pub user_lease_ttl_seconds: u64,

    pub activity_window_jitter_minutes: i64, // default 30

    pub room_join_delay_min_seconds: u64, // default 15
    pub room_join_delay_max_seconds: u64, // default 45
    pub synthetic_only_room_delay_multiplier: f32, // default 3.0

    pub empty_synthetic_room_leave_min_seconds: u64, // default 30
    pub empty_synthetic_room_leave_max_seconds: u64, // default 60

    pub synthetic_leave_after_game_min_seconds: u64, // default 5
    pub synthetic_leave_after_game_max_seconds: u64, // default 10

    pub max_new_users_online_per_tick: usize,
    pub max_users_offline_per_tick: usize,

    pub allow_synthetic_room_creation: bool,
    pub max_synthetic_owned_waiting_rooms_per_activity_area: usize,

    pub allow_mid_game_join: bool,
    pub max_score_for_mid_game_join: i32, // default 75
}
```

---

# 19. Metrics

Add metrics/logs:

```text
active_real_users_by_activity_area
active_synthetic_users_by_activity_area
target_synthetic_users_by_activity_area
scheduled_presence_users
demand_driven_users
synthetic_users_brought_online
synthetic_users_sent_offline
synthetic_room_joins
synthetic_spectator_joins
synthetic_owned_rooms_created
synthetic_owned_rooms_closed
room_discovery_same_area_hits
room_discovery_neighbor_hits
room_discovery_cross_area_hits
scheduler_tick_duration
lease_claim_success
lease_claim_conflict
lease_expired
```

---

# 20. Tests

## 20.1 ActivityArea tests

- user with city maps to city ActivityArea.
- user without city maps to region ActivityArea.
- user without region maps to country-timezone ActivityArea.
- fallback to timezone/global works.
- room activity area defaults to owner activity area.

## 20.2 Schedule tests

- schedule has 168 hourly buckets.
- default schedule generated from peak windows.
- local week_hour calculation is correct.
- activity windows apply ±30 min jitter.
- holidays use holiday profile.
- holiday stats do not pollute regular schedule.
- weekly adjustment hook can create new schedule version.

## 20.3 Target calculation tests

- scheduled presence target uses 10% ratio.
- target synthetic users is at least 1.5x active real users.
- room pressure can increase target above 1.5x.
- max/min limits are respected.
- ramp limits are respected.

## 20.4 Room discovery tests

- same ActivityArea rooms rank highest.
- neighbor ActivityArea rooms rank after same area.
- same country rooms rank after neighbor area.
- cross-area exploration adds some foreign rooms.
- synthetic users use same discovery path.

## 20.5 Room participation tests

- real-owned waiting room gets synthetic user after 15..45 sec.
- synthetic-only room gets next synthetic user after x3 delay.
- synthetic room with no real users does not start game when full.
- synthetic users leave empty room after 30..60 sec.
- synthetic users leave 5..10 sec after game end.
- closed room is removed only after last player and last spectator leaves.
- active public room accepts synthetic user only if max score <= 75.
- active public room with eliminated player is ignored.
- one user cannot be in two rooms.

## 20.6 Distributed tests

- two orchestrator instances do not claim same synthetic user.
- expired lease can be reclaimed.
- orchestrator death expires presence.
- standalone in-memory leases work.
- synthetic actions go through backend API, not direct room mutation.

---

# 21. Done criteria

This stage is complete when:

```text
- synthetic-user-orchestrator exists as a separate service;
- synthetic users are ordinary users for public room/game APIs;
- synthetic marker is internal only;
- every user has activity_area_id, timezone, country/region/city fields;
- ActivityArea model exists;
- ActivityArea schedules exist as 168 hourly weights;
- default schedules are generated from peak windows;
- holiday schedules/profiles are separate from regular weekly schedules;
- regional stats are collected by ActivityArea/week-hour;
- future weekly AI adjustment hook exists;
- 10% synthetic users can be online by schedule;
- schedule uses local timezone and ±30 min jitter;
- target synthetic online is at least 1.5x active real users;
- target can increase based on room pressure;
- rooms have activity_area_id;
- public room list is ranked by user ActivityArea;
- same-area rooms are preferred;
- neighbor-area rooms are supported;
- cross-area exploration exists;
- synthetic users use same discovery/ranking path;
- synthetic users can join waiting public rooms;
- synthetic users can join eligible active public rooms;
- synthetic users can create public rooms when needed;
- synthetic-only rooms use x3 join delay;
- synthetic-only full rooms do not start game;
- synthetic users can be spectators;
- synthetic users leave empty rooms after 30..60 sec;
- synthetic users leave 5..10 sec after game end;
- closed room cleanup waits for players and spectators;
- one user cannot be in more than one room;
- orchestrator works distributed with Redis leases;
- standalone mode works in-memory;
- no allow_bots room setting exists;
- synthetic users use the same users/rooms/presence/room_participants entities as real users;
- no parallel synthetic room/presence/player model exists;
- synthetic-specific tables are metadata/orchestration-only;
- all synthetic room/game actions go through the same public services as real user actions.
```

## Final architecture statement

Synthetic users are not “bots inserted into rooms”.

They are fake ordinary users controlled by a distributed orchestrator.

ActivityArea is the common model for:

```text
regional activity schedules
synthetic user online behavior
room discovery
regional analytics
future AI schedule tuning
```
