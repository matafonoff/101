# Stage 01 — Workspace, Crates, and Boundaries

## Goal

Add online-server-related crates without breaking existing local-only gameplay.

## Target structure

Add:

```text
/apps
  /game101-server

/crates
  /game101-protocol
  /game101-transport
  /game101-server-core
  /game101-storage
  /game101-redis
```

Existing crates remain:

```text
/crates/game101-core
/crates/game101-bots
/apps/mobile-tauri
```

## Responsibilities

### game101-protocol

- protobuf files;
- generated Rust types;
- envelope helpers;
- no transport code;
- no business logic.

### game101-transport

- transport abstraction;
- zenoh adapter;
- reconnect policy;
- transport events;
- no room/game business logic.

### game101-server-core

- application services;
- room actor;
- user/friend/room services;
- runtime state traits;
- service errors;
- protobuf-to-domain mapping orchestration.

### game101-storage

- PostgreSQL repositories;
- SQLx migrations integration;
- repository implementations.

### game101-redis

- optional Redis runtime-state implementation;
- room leases;
- session runtime data;
- snapshot storage;
- pub/sub or stream utilities.

### game101-server

- binary entrypoint;
- config;
- tracing;
- dependency wiring;
- zenoh gateway startup;
- graceful shutdown.

## Cargo workspace

Update root `Cargo.toml`:

```toml
[workspace]
members = [
  "apps/mobile-tauri/src-tauri",
  "apps/game101-server",
  "crates/game101-core",
  "crates/game101-bots",
  "crates/game101-protocol",
  "crates/game101-transport",
  "crates/game101-server-core",
  "crates/game101-storage",
  "crates/game101-redis",
]
resolver = "2"
```

Adapt paths to actual project structure if needed.

## Dependency rule

Allowed dependency direction:

```text
game101-server -> server-core -> storage traits / runtime traits
                -> game101-core
                -> game101-bots
                -> game101-protocol

game101-storage -> server-core traits
                 -> sqlx

game101-redis -> server-core runtime traits
               -> redis client

game101-transport -> game101-protocol

game101-protocol -> prost only
```

Forbidden:

- `game101-core` depending on server code;
- `game101-core` depending on transport;
- Angular depending on zenoh directly;
- server depending on Angular/Tauri UI code.

## Initial implementation tasks

1. Create crates.
2. Add empty `lib.rs` files with module placeholders.
3. Add compile-time dependency wiring.
4. Add root-level build/test commands if missing.
5. Ensure existing local-only build still works.

## Tests

Run:

```bash
cargo check --workspace
cargo test --workspace
```

If Angular build is available:

```bash
npm run build
```

## Done criteria

- Workspace compiles.
- New crates exist.
- Existing local-only game still compiles.
- No transport or server runtime logic implemented yet.
