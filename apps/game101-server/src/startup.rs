use std::sync::Arc;

use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use tokio::sync::watch;
use tracing::{error, info, warn};

use game101_redis::{InMemoryRuntimeStateStore, RedisRuntimeStateStore};
use game101_server_core::room::{BotService, Repositories};
use game101_server_core::runtime::RuntimeStateStore;
use game101_server_core::services::{AuthService, FriendService, RoomService, UserService};
use game101_storage::{PgFriendRepository, PgMatchRepository, PgRoomRepository, PgUserRepository};

use crate::config::{RedisConfig, ServerConfig};
use crate::gateway::Application;
use crate::health::{DependencyStatus, HealthStatus};

// ── Runtime state ──────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuntimeStoreMode {
    DistributedRedis,
    StandaloneMemory,
}

/// Outcome of the full startup sequence.
pub struct AppContext {
    pub config: ServerConfig,
    pub pg_pool: PgPool,
    pub runtime_mode: RuntimeStoreMode,
    pub runtime_store: Arc<dyn RuntimeStateStore>,
    pub health_tx: watch::Sender<HealthStatus>,
    pub application: Arc<Application>,
}

// ── Startup sequence ───────────────────────────────────────────────────────────

pub async fn run_startup(config: ServerConfig) -> anyhow::Result<AppContext> {
    info!(summary = %config.redacted_summary(), "starting game101-server");

    // Step 3: Connect PostgreSQL
    info!("connecting to PostgreSQL");
    let pg_pool = PgPoolOptions::new()
        .max_connections(config.postgres.max_connections)
        .connect(&config.postgres.dsn)
        .await
        .map_err(|e| {
            error!(error = %e, "PostgreSQL connection failed");
            e
        })?;
    info!("PostgreSQL connected");

    // Step 4: Run migrations
    if config.postgres.run_migrations {
        info!("running sqlx migrations");
        game101_storage::MIGRATOR
            .run(&pg_pool)
            .await
            .map_err(|e| {
                error!(error = %e, "migration failed");
                e
            })?;
        info!("migrations applied");
    }

    // Step 5–7: Redis probe + runtime store selection
    let (runtime_mode, redis_status, runtime_store) =
        build_runtime_store(config.redis.as_ref(), &config).await;

    // Step 8: Build Application (service wiring)
    let application = build_application(&pg_pool, runtime_store.clone(), &config);

    info!("application services built");
    let zenoh_status = DependencyStatus::Ok;

    // Build initial health snapshot
    let health = HealthStatus {
        node_id: config.node_id.clone(),
        runtime_mode: match &runtime_mode {
            RuntimeStoreMode::DistributedRedis => crate::health::RuntimeMode::DistributedRedis,
            RuntimeStoreMode::StandaloneMemory => crate::health::RuntimeMode::StandaloneMemory,
        },
        postgres: DependencyStatus::Ok,
        redis: redis_status,
        zenoh: zenoh_status,
    };

    let (health_tx, _) = watch::channel(health);

    info!(
        node_id = %config.node_id,
        runtime_mode = ?runtime_mode,
        "startup complete"
    );

    Ok(AppContext {
        config,
        pg_pool,
        runtime_mode,
        runtime_store,
        health_tx,
        application,
    })
}

// ── Runtime store selection ────────────────────────────────────────────────────

async fn build_runtime_store(
    redis_cfg: Option<&RedisConfig>,
    server_cfg: &ServerConfig,
) -> (RuntimeStoreMode, DependencyStatus, Arc<dyn RuntimeStateStore>) {
    let Some(cfg) = redis_cfg else {
        info!("Redis not configured; using standalone memory runtime");
        return (
            RuntimeStoreMode::StandaloneMemory,
            DependencyStatus::unavailable("not configured"),
            Arc::new(InMemoryRuntimeStateStore::new()),
        );
    };

    // Attempt to connect a real Redis client
    match RedisRuntimeStateStore::new(&cfg.dsn) {
        Ok(store) => {
            // Verify liveness with a quick PING
            let ping_ok = {
                use redis::AsyncCommands;
                let client = redis::Client::open(cfg.dsn.as_str());
                match client {
                    Ok(c) => c.get_multiplexed_async_connection().await.is_ok(),
                    Err(_) => false,
                }
            };

            if ping_ok {
                info!("Redis connected; using distributed runtime");
                (
                    RuntimeStoreMode::DistributedRedis,
                    DependencyStatus::Ok,
                    Arc::new(store),
                )
            } else if server_cfg.runtime.standalone_if_redis_unavailable {
                warn!("Redis unreachable; falling back to standalone memory runtime");
                (
                    RuntimeStoreMode::StandaloneMemory,
                    DependencyStatus::degraded("unreachable; running standalone"),
                    Arc::new(InMemoryRuntimeStateStore::new()),
                )
            } else {
                error!("Redis unreachable and standalone fallback is disabled");
                (
                    RuntimeStoreMode::StandaloneMemory,
                    DependencyStatus::unavailable("unreachable and fallback disabled"),
                    Arc::new(InMemoryRuntimeStateStore::new()),
                )
            }
        }
        Err(e) => {
            warn!(error = %e, "Redis client creation failed; using standalone");
            (
                RuntimeStoreMode::StandaloneMemory,
                DependencyStatus::unavailable(&format!("client error: {e}")),
                Arc::new(InMemoryRuntimeStateStore::new()),
            )
        }
    }
}

// ── Application builder ────────────────────────────────────────────────────────

fn build_application(
    pg_pool: &PgPool,
    runtime_store: Arc<dyn RuntimeStateStore>,
    _config: &ServerConfig,
) -> Arc<Application> {
    let user_repo = Arc::new(PgUserRepository::new(pg_pool.clone()));
    let room_repo = Arc::new(PgRoomRepository::new(pg_pool.clone()));
    let match_repo = Arc::new(PgMatchRepository::new(pg_pool.clone()));
    let friend_repo = Arc::new(PgFriendRepository::new(pg_pool.clone()));

    let repos = Arc::new(Repositories {
        rooms: room_repo.clone(),
        matches: match_repo.clone(),
        users: user_repo.clone(),
    });

    let auth_svc = Arc::new(AuthService::new(user_repo.clone(), runtime_store.clone()));
    let user_svc = Arc::new(UserService::new(user_repo.clone()));
    let friend_svc = Arc::new(FriendService::new(friend_repo, user_repo));
    let room_svc = Arc::new(RoomService::new(room_repo));
    let bot_svc = BotService::new();

    Application::new(auth_svc, user_svc, friend_svc, room_svc, runtime_store, repos, bot_svc)
}

// ── Health query handler ───────────────────────────────────────────────────────

/// Register a Zenoh health queryable at the stable key defined as `HEALTH_QUERYABLE` in `game101-transport`.
pub async fn register_health_handler(
    session: &zenoh::Session,
    health_rx: watch::Receiver<HealthStatus>,
) -> anyhow::Result<()> {
    let key = game101_transport::HEALTH_QUERYABLE.to_string();

    info!(%key, "registering health queryable");

    let queryable = session
        .declare_queryable(&key as &str)
        .await
        .map_err(|e| anyhow::anyhow!("zenoh queryable failed: {e}"))?;

    tokio::spawn(async move {
        loop {
            match queryable.recv_async().await {
                Ok(query) => {
                    let status = health_rx.borrow().clone();
                    match serde_json::to_vec(&status) {
                        Ok(payload) => {
                            let _ = query.reply(key.clone(), payload).await;
                        }
                        Err(e) => {
                            warn!(error = %e, "failed to serialize health status");
                        }
                    }
                }
                Err(_) => break,
            }
        }
    });

    Ok(())
}
