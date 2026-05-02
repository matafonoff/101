/// Integration tests for game101-server startup sequence.
///
/// Requires services running on localhost:
///   - PostgreSQL: DATABASE_URL=postgres://postgres:postgres@localhost/game101_test
///   - Redis (optional): redis://localhost:6379
///
/// Run with:
///   DATABASE_URL=postgres://... cargo test -p game101-server --test startup

use game101_server::config::ServerConfig;
use game101_server::health::{DependencyStatus, RuntimeMode};
use game101_server::startup::{run_startup, RuntimeStoreMode};

/// Helper: build a `ServerConfig` that points to the local test database.
fn local_config(with_redis: bool) -> ServerConfig {
    use game101_server::config::{PostgresConfig, RedisConfig, RuntimeConfig, ZenohServerConfig};
    use game101_transport::security::{
        RuntimeEnvironment, SecureTransportConfig, SecureTransportMode,
    };

    let postgres_dsn = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres:postgres@localhost/game101_test".into());

    ServerConfig {
        node_id: format!("test-node-{}", uuid::Uuid::new_v4()),
        postgres: PostgresConfig {
            dsn: postgres_dsn,
            run_migrations: true,
            max_connections: 2,
        },
        redis: if with_redis {
            Some(RedisConfig { dsn: "redis://127.0.0.1:6379".into() })
        } else {
            None
        },
        zenoh: ZenohServerConfig {
            config_path: None,
            security: SecureTransportConfig {
                mode: SecureTransportMode::PlaintextDevOnly,
                environment: RuntimeEnvironment::Development,
                server_name: None,
                ca_certificate_path: None,
                client_certificate_path: None,
                client_private_key_path: None,
                server_certificate_path: None,
                server_private_key_path: None,
                require_client_certificate: false,
                allow_insecure_plaintext: true,
            },
            listen_endpoints: vec![],
        },
        runtime: RuntimeConfig::default(),
        health_http_listen: "127.0.0.1:18090".parse().expect("socket addr"),
    }
}

// ── Postgres-only startup ─────────────────────────────────────────────────────

#[tokio::test]
async fn server_starts_with_postgres_only() {
    let ctx = run_startup(local_config(false)).await.expect("startup failed");
    assert_eq!(ctx.runtime_mode, RuntimeStoreMode::StandaloneMemory);
    let health = ctx.health_tx.borrow();
    assert!(health.postgres.is_ok(), "postgres should be ok");
    assert_eq!(health.runtime_mode, RuntimeMode::StandaloneMemory);
}

// ── Redis absent → standalone mode ────────────────────────────────────────────

#[tokio::test]
async fn redis_absent_falls_back_to_standalone() {
    use game101_server::config::RedisConfig;

    // Point Redis at a port nothing is listening on.
    let mut cfg = local_config(false);
    cfg.redis = Some(RedisConfig { dsn: "redis://127.0.0.1:19999".into() });
    cfg.runtime.standalone_if_redis_unavailable = true;

    let ctx = run_startup(cfg).await.expect("startup should succeed in standalone fallback");
    assert_eq!(ctx.runtime_mode, RuntimeStoreMode::StandaloneMemory);

    let health = ctx.health_tx.borrow();
    assert!(
        !health.redis.is_ok(),
        "redis should not be ok when nothing is on port 19999"
    );
}

// ── Redis absent + fallback disabled → health reflects unavailable ────────────
// (We do NOT call run_startup here because it returns Ok() and lets main() abort;
//  we just verify the health snapshot reflects the right status.)

#[tokio::test]
async fn redis_absent_fallback_disabled_health_shows_unavailable() {
    use game101_server::config::RedisConfig;

    let mut cfg = local_config(false);
    cfg.redis = Some(RedisConfig { dsn: "redis://127.0.0.1:19998".into() });
    cfg.runtime.standalone_if_redis_unavailable = false;

    let ctx = run_startup(cfg).await.expect("run_startup returns Ok even when fallback disabled");

    let health = ctx.health_tx.borrow();
    assert!(
        matches!(&health.redis, DependencyStatus::Unavailable { .. }),
        "redis status should be Unavailable"
    );
}

// ── Redis available → distributed mode ───────────────────────────────────────

#[tokio::test]
async fn redis_available_uses_distributed_mode() {
    // Skip if Redis is not reachable on localhost:6379
    if tokio::net::TcpStream::connect("127.0.0.1:6379").await.is_err() {
        eprintln!("SKIP: Redis not available on localhost:6379");
        return;
    }

    let ctx = run_startup(local_config(true)).await.expect("startup failed");
    assert_eq!(ctx.runtime_mode, RuntimeStoreMode::DistributedRedis);

    let health = ctx.health_tx.borrow();
    assert!(health.redis.is_ok());
    assert_eq!(health.runtime_mode, RuntimeMode::DistributedRedis);
}
