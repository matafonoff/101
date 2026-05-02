# Stage 04 — Server Config, Startup, and Health

## Goal

Create the backend binary that starts with PostgreSQL, optional Redis, and zenoh.

## App

Work in:

```text
/apps/game101-server
```

## Config

Create:

```rust
pub struct ServerConfig {
    pub node_id: String,
    pub postgres: PostgresConfig,
    pub redis: Option<RedisConfig>,
    pub zenoh: ZenohServerConfig,
    pub runtime: RuntimeConfig,
    pub health_http_listen: SocketAddr,
}

pub struct RuntimeConfig {
    pub standalone_if_redis_unavailable: bool,
    pub room_snapshot_after_every_command: bool,
    pub bot_min_delay_ms: u64,
    pub bot_max_delay_ms: u64,
}
```

Environment variables:

```text
GAME101_NODE_ID
GAME101_POSTGRES_DSN
GAME101_REDIS_DSN
GAME101_STANDALONE_IF_REDIS_UNAVAILABLE
GAME101_ZENOH_CONFIG_PATH
GAME101_BOT_MIN_DELAY_MS
GAME101_BOT_MAX_DELAY_MS
GAME101_HEALTH_HTTP_ADDR
RUST_LOG
```

## Startup sequence

1. Load config.
2. Initialize tracing.
3. Connect PostgreSQL.
4. Run migrations if configured.
5. Try Redis if configured.
6. If Redis fails and standalone fallback enabled, continue with in-memory runtime store.
7. If Redis fails and fallback disabled, fail startup.
8. Open zenoh session.
9. Build application container.
10. Start zenoh gateway.
11. Start background workers.
12. Wait for shutdown signal.

## Runtime mode

```rust
pub enum RuntimeMode {
    DistributedRedis,
    StandaloneMemory,
}
```

## Health

### HTTP (orchestration)

After the Zenoh gateway is ready, bind `GAME101_HEALTH_HTTP_ADDR` (default `0.0.0.0:8090`) and serve:

- `GET /health` — JSON [`HealthStatus`]; **200** if `HealthStatus::is_healthy()`, else **503**
- `GET /live` — **200** while the process is serving (liveness)

Used by Docker `HEALTHCHECK`, load balancers, and `curl`.

### Zenoh (in-band)

Expose health through zenoh query:

```text
game101/v1/health/{node_id}
```

Response includes:

```rust
pub struct HealthStatus {
    pub node_id: String,
    pub runtime_mode: RuntimeMode,
    pub postgres: DependencyStatus,
    pub redis: DependencyStatus,
    pub zenoh: DependencyStatus,
}
```

## Logging

Use `tracing`.

Log:

- startup config without secrets;
- PostgreSQL connection status;
- Redis fallback decision;
- zenoh startup;
- graceful shutdown;
- dependency failures.

Do not log:

- DB passwords;
- session tokens;
- hidden card state in production.

## Tests

- config loads from env;
- Redis absent -> standalone when allowed;
- Redis absent -> startup error when not allowed;
- health status serializes.

## Local Docker iteration speed

For day-to-day local backend work, use Docker build target `runtime-dev`
(debug profile) instead of release:

```bash
GAME101_DOCKER_TARGET=runtime-dev docker compose up --build
```

Use `runtime` for production-like checks:

```bash
GAME101_DOCKER_TARGET=runtime docker compose up --build
```

Detailed guidance (cache behavior, rebuild triggers, command set) lives in
`docs/context/docker_server_builds.md`.

## Done criteria

- server binary starts;
- server can run PostgreSQL-only;
- server can run PostgreSQL + Redis;
- health query handler exists;
- no room logic yet.
