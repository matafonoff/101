# Game 101

A mobile/desktop card game based on Siberian "101" rules — a Crazy-Eights /
Mau-Mau / Uno cousin played with a 36-card deck, with point scoring, queen
suit-declarations, and player elimination at 102 points.

This repository contains the **first local-only playable build**: one human
seat against 1–5 bots, no networking. The architecture is split between a
pure Rust game engine, a Rust bot crate, a Tauri 2 shell, and an Angular UI,
so the core stays independent and ready for a future authoritative server.

If you just want to run it, jump to [Run the app](#run-the-app). Detailed
play-tester notes live in [`docs/local-playable.md`](docs/local-playable.md).

## What's in this repo

```text
.
├── Cargo.toml                       # Rust workspace root
├── Dockerfile                       # Multi-stage build for game101-server
├── docker-compose.yml               # Full backend stack (PostgreSQL + Redis + server)
├── .env.example                     # All supported environment variables
├── apps/
│   ├── mobile-tauri/                # Angular UI + Tauri 2 shell (mobile/desktop client)
│   │   ├── src/                     # Angular app (standalone components, signals)
│   │   └── src-tauri/               # Tauri Rust shell (game101-tauri crate)
│   └── game101-server/              # Online multiplayer server binary
├── crates/
│   ├── game101-core/                # Pure game engine (no UI, no Tauri)
│   ├── game101-bots/                # Bot strategies + 1000-seed simulation suite
│   ├── game101-protocol/            # Protobuf schema + generated Rust types
│   ├── game101-transport/           # Zenoh transport abstraction + reconnect logic
│   ├── game101-server-core/         # Services, room actor, rate limiting, projection
│   ├── game101-storage/             # PostgreSQL repositories + migrations
│   ├── game101-redis/               # Redis runtime state store
│   └── game101-orchestrator/        # Synthetic user (bot) scheduler
└── docs/                            # Stage specs and live design notes
```

| Layer | Crate / package | Role |
|-------|-----------------|------|
| Engine | [`crates/game101-core`](crates/game101-core) | Cards, rules, command/event sourcing, scoring, `validate_state` |
| Bots | [`crates/game101-bots`](crates/game101-bots) | `Dummy` / `Intermediate` / `Pro` strategies + external memory |
| Shell | [`apps/mobile-tauri/src-tauri`](apps/mobile-tauri/src-tauri) | Tauri 2 commands, local runtime, online client, DTO mapping |
| UI | [`apps/mobile-tauri/src/app`](apps/mobile-tauri/src/app) | Angular stores and components (signals, OnPush, BEM SCSS) |
| Server | [`apps/game101-server`](apps/game101-server) | Authoritative online server: Zenoh gateway, room actor, bots |
| Protocol | [`crates/game101-protocol`](crates/game101-protocol) | Protobuf schema (`game101/*.proto`) + `prost`-generated types |
| Transport | [`crates/game101-transport`](crates/game101-transport) | Zenoh adapter, reconnect/backoff, signed envelopes |
| Storage | [`crates/game101-storage`](crates/game101-storage) | `sqlx` PostgreSQL repos + single consolidated migration |

The Rust core is the source of truth for every rule. Angular and the Tauri
layer never duplicate game logic; they only translate to/from DTOs.

## Tech stack

- **Rust 2021/2024 edition**, MSRV 1.77.2 (verified with rustc ≥ 1.91).
- **Tauri 2** (`tauri-plugin-log`, `serde`, `rand`, `uuid`).
- **Angular 21** (standalone APIs, signals, `ChangeDetectionStrategy.OnPush`).
- **TypeScript 5.9 strict**, **SCSS** with **BEM**.
- **Vitest 4** + **jsdom** for Angular unit tests.

## Prerequisites

You need each of these locally before running anything:

1. **Rust toolchain** — install via [rustup](https://rustup.rs):

   ```bash
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   rustup default stable
   ```

   Confirm: `rustc --version` (≥ 1.77.2 required, latest stable recommended).

2. **Node.js 20 LTS or newer + npm**. The repo is tested with Node 24
   and npm 11 (`packageManager` in `package.json` pins npm 11.6.2).

3. **Tauri 2 system prerequisites** — see the official guide:  
   <https://tauri.app/start/prerequisites/>

   - **macOS**: Xcode Command Line Tools (`xcode-select --install`).
   - **Linux**: `webkit2gtk-4.1`, `libssl-dev`, `libayatana-appindicator3-dev`,
     `librsvg2-dev`, `build-essential`, `curl`, `wget`, `file`. Distro-specific
     package names are listed in the link above.
   - **Windows**: WebView2 (preinstalled on Win 11), MSVC C++ build tools.

4. **(Mobile only, optional)** Android Studio / Xcode if you want to target
   `tauri android dev` or `tauri ios dev`. Desktop is fully supported without
   them.

## Getting started

```bash
# Clone
git clone <repo-url> game101 && cd game101

# Install npm dependencies for the UI / Tauri CLI
cd apps/mobile-tauri
npm install
cd ../..
```

Cargo will fetch Rust dependencies on first build (`cargo build`,
`cargo test`, etc.).

## Run the app

### Desktop dev shell (recommended)

Hot-reload Angular, embedded in a Tauri window:

```bash
cd apps/mobile-tauri
npx tauri dev
```

The first run takes longer (Rust deps + first compile). Subsequent runs reuse
the build cache.

### Angular only (no native shell)

Useful for quick UI iteration. The browser fallback for `LocalGameApi` is a
stub that throws on every call, so the gameplay path still requires Tauri —
but components, layout, and styles render fine in the browser.

```bash
cd apps/mobile-tauri
npm start              # ng serve on http://localhost:4200
```

### Production build

```bash
cd apps/mobile-tauri
npx tauri build        # bundles a desktop installer for the host OS
```

## Tests and quality gates

The project uses three suites that all must stay green:

```bash
# Rust: every crate, including the 1000-seed all-bot simulation
cargo test

# Rust: type-check the whole workspace
cargo check

# Angular bundle
cd apps/mobile-tauri
npm run build

# Angular unit tests (vitest under jsdom)
npm test
```

Numbers from the current build:

| Suite | Count |
|-------|-------|
| `game101-core` unit tests | 126 |
| `game101-bots` unit tests | 85 |
| `game101-bots` integration (`full_game_sim.rs`, 1000 seeded games) | 1 |
| `game101-server-core` unit tests | 42 |
| `game101-server` (gateway + config) | 13 |
| `game101-tauri` unit tests | 62 |
| Angular vitest cases | 62 (across 11 files) |

The simulation harness (`crates/game101-bots/tests/full_game_sim.rs`) plays
1000 seeded all-bot games to completion and asserts
`game101_core::validate_state` after every transition. Any engine, bot, or
deck-multiset regression surfaces as a deterministic failure with the seed
and command index.

## Architecture overview

```mermaid
flowchart LR
  ui[Angular UI] -->|invoke| tauri[Tauri commands]
  tauri --> runtime[LocalGameRuntime]
  runtime --> core[game101-core engine]
  runtime --> bots[game101-bots strategies]
  bots --> core
  core --> events[GameEvent stream]
  events --> runtime
  runtime --> dto[LocalGameViewDto]
  dto --> ui
```

- **`game101-core`** owns the deck, rules, command handler (`handle_command`),
  event applier (`apply_event`), scoring, and the cross-cutting
  `validate_state` invariant audit.
- **`game101-bots`** implements three difficulty tiers (`Dummy`,
  `Intermediate`, `Pro`) as stateless `BotStrategy` impls plus external
  `BotMemory` for dislikes, queen-save heuristics, and (Pro only) discard
  tracking.
- **`game101-tauri`** holds the runtime in `Arc<Mutex<LocalGameRuntime>>`,
  wraps each Rust API as a Tauri command, masks hidden information for bots
  in DTOs, and logs structured `info!` / `debug!` / `warn!` lines without
  ever including hidden card payloads.
- **Angular UI** consumes a single `LocalGameStore` (signals + computeds:
  `currentPlayer`, `roundWinner`, `gameWinner`, `direction`, …). Components
  are standalone, OnPush, BEM-styled. Conventions are documented in
  [`docs/context/angular_conventions.md`](docs/context/angular_conventions.md).

## Game rules at a glance

- 36-card deck, suits: clubs / diamonds / hearts / spades; ranks 6–10, J, Q,
  K, A.
- Initial deal: 4 cards per player, dealer keeps 3 and flips the next as the
  opening card. Opening-card effects fire immediately.
- Cover by **suit**, **rank**, or **queen** (queens declare a suit).
- Specials: **6** = +1 draw and skip, **7** = +2 draw and skip, **K♠** =
  +4 draw and skip, **A** = skip, **Q** = wild + declare suit, **8** =
  must cover own 8 before ending the turn, **10** = optional reverse
  direction (rule-toggleable).
- Round ends when a player empties their hand. Round-end queens grant the
  winner a negative bonus (Q = −20, Q♠ = −40); other players score the
  point value of their remaining cards.
- Total score reset on exact ±101; eliminated at >101. When a player is
  eliminated, **their hand merges into the discard pile** so the 36-card
  multiset stays balanced.
- Game ends when only one player remains active.

Full rule text lives at the top of
[`docs/00_project_context.md`](docs/00_project_context.md).

## Repository conventions

- **Stage docs** in `docs/NN_*.md` describe each implemented feature stage.
  `docs/local-playable.md` is the player-facing summary of the current build.
- **Angular code style** — see
  [`docs/context/angular_conventions.md`](docs/context/angular_conventions.md):
  `inject()` only, ECMAScript private fields (`#`), `protected _` for
  template-only members, `effect()` calls in constructors, every component /
  directive / service has a co-located `*.spec.ts`.
- **Docker server builds** — see
  [`docs/context/docker_server_builds.md`](docs/context/docker_server_builds.md):
  `runtime` vs `runtime-dev` targets, caching behavior, and fastest local loop.
- **Rust** — engines and bots are unit-tested heavily; UI/runtime concerns
  stay out of `game101-core`; `validate_state` is the canonical invariant
  contract for higher layers and CI-level simulations.

---

## Online server (backend)

The server is a stateful Rust binary that handles authenticated sessions,
room lifecycle, authoritative game execution, bot orchestration, and event
publishing over [Zenoh](https://zenoh.io/).

### Architecture

```mermaid
flowchart LR
  client[Tauri client] -- zenoh TCP --> gateway[ZenohGateway]
  gateway --> auth[AuthService]
  gateway --> rooms[RoomService]
  gateway --> friends[FriendService]
  gateway --> actor[RoomActor]
  actor --> engine[game101-core]
  actor --> bots[game101-bots]
  gateway --> postgres[(PostgreSQL)]
  gateway --> redis[(Redis)]
  actor -- room events --> gateway
  gateway -- pub/sub --> client
```

- **ZenohGateway** decodes `ClientEnvelope` protobuf messages, applies rate
  limits and authentication, dispatches to services, and publishes
  `ServerEnvelope` responses and room events.
- **RoomActor** is a per-room tokio task holding the authoritative
  `GameState`. It processes commands, runs bots, and persists snapshots to
  Redis.
- **PostgreSQL** stores users, rooms, matches, friendships, and the
  append-only event journal.
- **Redis** holds live session tokens and room snapshots for fast access and
  multi-node failover. When Redis is unavailable the server falls back to an
  in-memory store (controlled by `GAME101_STANDALONE_IF_REDIS_UNAVAILABLE`).

### Prerequisites (server only)

In addition to Rust and Docker:

- [Docker Desktop](https://www.docker.com/products/docker-desktop/) or Docker
  Engine + Compose plugin (version ≥ 2.20).
- `protoc` (Protocol Buffers compiler) if building outside Docker:
  - macOS: `brew install protobuf`
  - Ubuntu/Debian: `apt install protobuf-compiler`
  - Windows: `choco install protoc`

### Run locally — Docker Compose (recommended)

The full backend (PostgreSQL + Redis + game101-server) in one command:

```bash
# 1. Create your local env file (edit credentials if needed)
cp .env.example .env

# 2. Start everything (default is production-like release image)
docker compose up --build

# 3. The server is ready when you see:
#    INFO game101_server: game101-server running; waiting for shutdown signal
#    The Zenoh endpoint is available on tcp/localhost:7447
#    HTTP health: curl -s http://localhost:8090/health   (liveness: /live)

# Stop and remove containers (keep data volumes)
docker compose down

# Stop and wipe all data (clean reset)
docker compose down -v
```

To rebuild after code changes:

```bash
docker compose build game101-server
docker compose up
```

### Build profiles: release vs fast dev

The server image supports two Docker targets:

- `runtime` (default) — production-like, uses `cargo build --release`.
- `runtime-dev` — faster local iteration, uses debug build.

Use the fast dev target when you are iterating on server code:

```bash
GAME101_DOCKER_TARGET=runtime-dev docker compose up --build
```

Switch back to production-like release build:

```bash
GAME101_DOCKER_TARGET=runtime docker compose up --build
```

Notes:

- The Dockerfile uses BuildKit cache mounts for Cargo registry/git/target.
- `.dockerignore` excludes Angular app sources from server image context to
  avoid invalidating server build cache on frontend-only changes.

### Run locally — infrastructure only + cargo run

Useful for faster iteration with hot-recompile. The default `docker-compose.yml`
does **not** publish PostgreSQL or Redis on the host. **Traefik** publishes
`7447` (Zenoh TCP) and `8090` (HTTP `/health`, `/live`) and forwards to
`game101-server`; the server container is not exposed directly. Containers still
reach Postgres and Redis as `postgres:5432` and `redis:6379` inside the Compose
network.

To run `cargo run --bin game101-server` **on the host** against Dockerized
Postgres/Redis, publish their ports locally with a Compose override, for example
`docker-compose.override.yml` next to `docker-compose.yml`:

```yaml
services:
  postgres:
    ports:
      - "5432:5432"
  redis:
    ports:
      - "6379:6379"
```

Then:

```bash
docker compose up postgres redis
cp .env.example .env
# Set GAME101_POSTGRES_DSN / GAME101_REDIS_DSN to 127.0.0.1 (see .env.example).
source .env
cargo run --release --bin game101-server
```

The server automatically runs database migrations on startup
(`GAME101_RUN_MIGRATIONS` is always `true` in the current config).

### Run remotely — VPS / cloud deployment

1. **Push the image** to a registry, or copy source and build on the server.

   ```bash
   # Option A — build and push to Docker Hub (or any registry)
   docker build -t yourname/game101-server:latest .
   docker push yourname/game101-server:latest
   ```

2. **On the remote host**, create an `.env` file with production credentials:

   ```bash
   scp .env.example user@host:/opt/game101/.env
   ssh user@host
   cd /opt/game101
   # Edit .env: set strong POSTGRES_PASSWORD, GAME101_NODE_ID, etc.
   nano .env
   ```

3. **Start the stack**:

   ```bash
   # Option A — build from source on the remote host
   git clone <repo-url> /opt/game101 && cd /opt/game101
   docker compose up -d --build

   # Option B — use the pre-built image (edit docker-compose.yml first:
   #   replace `build: .` with `image: yourname/game101-server:latest`)
   docker compose up -d
   ```

4. **Expose the Zenoh port** (default `7447/tcp`) in your firewall / security
   group so clients can reach the server.

5. **Production checklist**:
   - Set `GAME101_STANDALONE_IF_REDIS_UNAVAILABLE=false` — forces Redis as a
     hard dependency so that multi-node state stays consistent.
   - Set `RUST_LOG=warn` to reduce log volume.
   - Mount TLS certificates and set `GAME101_ZENOH_CONFIG_PATH` to a Zenoh
     mTLS config (see `config/zenoh/` for templates).
   - Put PostgreSQL and Redis behind private networking; do not expose their
     ports publicly.

### Environment variables reference

| Variable | Required | Default | Description |
|---|---|---|---|
| `GAME101_POSTGRES_DSN` | **yes** | — | Full PostgreSQL connection string |
| `GAME101_REDIS_DSN` | no | — | Redis URL; omit to run in standalone/memory mode |
| `GAME101_NODE_ID` | no | auto (UUID) | Human-readable server identity in logs / health |
| `GAME101_STANDALONE_IF_REDIS_UNAVAILABLE` | no | `true` | Fall back to in-memory if Redis is down |
| `GAME101_BOT_MIN_DELAY_MS` | no | `1000` | Minimum bot "think" time (ms) |
| `GAME101_BOT_MAX_DELAY_MS` | no | `3000` | Maximum bot "think" time (ms) |
| `GAME101_ZENOH_CONFIG_PATH` | no | — | Path to Zenoh JSON5 config (TLS/mTLS) |
| `GAME101_HEALTH_HTTP_ADDR` | no | `0.0.0.0:8090` | Bind address for HTTP `GET /health` and `GET /live` probes |
| `RUST_LOG` | no | `info` | Tracing log filter (`info`, `debug`, `game101=trace`, …) |

Docker Compose reads the following variables for credentials and for **host**
ports on **`game101-server` only** (PostgreSQL and Redis are internal-only in
the default file):

| Variable | Default | Description |
|---|---|---|
| `POSTGRES_DB` | `game101` | Database name |
| `POSTGRES_USER` | `game101` | Database user |
| `POSTGRES_PASSWORD` | `game101` | Database password (set a strong value in production) |
| `ZENOH_PORT` | `7447` | Host port for the Zenoh endpoint |
| `GAME101_HEALTH_HTTP_PORT` | `8090` | Host port mapped to HTTP `/health` inside the container |

### Database migrations

Migrations live in `crates/game101-storage/migrations/0001_schema.sql` as a
single consolidated file. The server runs them automatically on startup via
`sqlx::migrate!`.

To run migrations manually (useful in CI or when the server is not running):

```bash
# Install sqlx-cli if not already installed
cargo install sqlx-cli --no-default-features --features postgres

# Run migrations against a local database
sqlx migrate run \
  --source crates/game101-storage/migrations \
  --database-url "postgres://game101:game101@localhost:5432/game101"
```

> **⚠ Fresh database required after schema consolidation.**  
> If you have a database that ran the old incremental migrations (0001–0009),
> the consolidated file will conflict with the existing migration history.
> Drop and recreate the database:
> ```bash
> docker compose down -v   # removes the postgres_data volume
> docker compose up
> ```

---

## Non-goals

These are explicitly **out of scope** for the current build:

- Wallet, payments, in-app purchases
- Cosmetics / customisation
- Moderation, chat, reporting
- Bluetooth / local-network play
- Pass-and-play on the same device

## License

TBD (no SPDX header is set in `apps/mobile-tauri/src-tauri/Cargo.toml` yet).
Pick a license before any external distribution.
