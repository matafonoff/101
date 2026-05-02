use std::net::SocketAddr;
use std::path::PathBuf;

use thiserror::Error;

use game101_transport::security::{RuntimeEnvironment, SecureTransportConfig, SecureTransportMode};

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("required env var {0} is missing")]
    MissingEnvVar(&'static str),
    #[error("invalid value for {var}: {reason}")]
    InvalidValue { var: &'static str, reason: String },
}

// ── Sub-configs ────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct PostgresConfig {
    pub dsn: String,
    pub run_migrations: bool,
    pub max_connections: u32,
}

#[derive(Clone, Debug)]
pub struct RedisConfig {
    pub dsn: String,
}

#[derive(Clone, Debug)]
pub struct ZenohServerConfig {
    pub config_path: Option<PathBuf>,
    pub security: SecureTransportConfig,
    pub listen_endpoints: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct RuntimeConfig {
    pub standalone_if_redis_unavailable: bool,
    pub room_snapshot_after_every_command: bool,
    pub bot_min_delay_ms: u64,
    pub bot_max_delay_ms: u64,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            standalone_if_redis_unavailable: true,
            room_snapshot_after_every_command: false,
            bot_min_delay_ms: 1_000,
            bot_max_delay_ms: 3_000,
        }
    }
}

// ── Top-level config ───────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub node_id: String,
    pub postgres: PostgresConfig,
    pub redis: Option<RedisConfig>,
    pub zenoh: ZenohServerConfig,
    pub runtime: RuntimeConfig,
    /// TCP bind address for HTTP `/health` and `/live` (orchestration probes).
    pub health_http_listen: SocketAddr,
}

impl ServerConfig {
    /// Load config from environment variables.
    ///
    /// Does **not** log the DSN or any secrets.
    pub fn from_env() -> Result<Self, ConfigError> {
        let node_id = env_str("GAME101_NODE_ID")
            .unwrap_or_else(|_| format!("node-{}", uuid::Uuid::new_v4()));

        let postgres_dsn = env_required("GAME101_POSTGRES_DSN")?;

        let redis = env_str("GAME101_REDIS_DSN").ok().map(|dsn| RedisConfig { dsn });

        let standalone_if_redis_unavailable =
            env_bool("GAME101_STANDALONE_IF_REDIS_UNAVAILABLE", true)?;

        let bot_min_delay_ms = env_u64("GAME101_BOT_MIN_DELAY_MS", 1_000)?;
        let bot_max_delay_ms = env_u64("GAME101_BOT_MAX_DELAY_MS", 3_000)?;

        let zenoh_config_path = env_str("GAME101_ZENOH_CONFIG_PATH").ok().map(PathBuf::from);

        let security = default_server_security();

        let health_http_listen = env_socket_addr("GAME101_HEALTH_HTTP_ADDR", "0.0.0.0:8090")?;

        Ok(ServerConfig {
            node_id,
            postgres: PostgresConfig {
                dsn: postgres_dsn,
                run_migrations: true,
                max_connections: 10,
            },
            redis,
            zenoh: ZenohServerConfig {
                config_path: zenoh_config_path,
                security,
                listen_endpoints: vec!["tcp/0.0.0.0:7447".into()],
            },
            runtime: RuntimeConfig {
                standalone_if_redis_unavailable,
                bot_min_delay_ms,
                bot_max_delay_ms,
                ..RuntimeConfig::default()
            },
            health_http_listen,
        })
    }

    /// Return a redacted summary safe to log at startup.
    pub fn redacted_summary(&self) -> String {
        format!(
            "node_id={} postgres=<dsn-redacted> redis={} zenoh_config={:?} health_http={}",
            self.node_id,
            if self.redis.is_some() { "configured" } else { "not configured" },
            self.zenoh.config_path,
            self.health_http_listen,
        )
    }
}

// ── Helpers ────────────────────────────────────────────────────────────────────

fn env_required(var: &'static str) -> Result<String, ConfigError> {
    std::env::var(var).map_err(|_| ConfigError::MissingEnvVar(var))
}

fn env_str(var: &'static str) -> Result<String, ConfigError> {
    std::env::var(var).map_err(|_| ConfigError::MissingEnvVar(var))
}

fn env_bool(var: &'static str, default: bool) -> Result<bool, ConfigError> {
    match std::env::var(var) {
        Err(_) => Ok(default),
        Ok(v) => match v.to_lowercase().as_str() {
            "1" | "true" | "yes" => Ok(true),
            "0" | "false" | "no" => Ok(false),
            _ => Err(ConfigError::InvalidValue {
                var,
                reason: format!("expected true/false/1/0, got '{v}'"),
            }),
        },
    }
}

fn env_u64(var: &'static str, default: u64) -> Result<u64, ConfigError> {
    match std::env::var(var) {
        Err(_) => Ok(default),
        Ok(v) => v.parse::<u64>().map_err(|_| ConfigError::InvalidValue {
            var,
            reason: format!("expected integer, got '{v}'"),
        }),
    }
}

fn env_socket_addr(var: &'static str, default: &str) -> Result<SocketAddr, ConfigError> {
    let raw = std::env::var(var).unwrap_or_else(|_| default.to_string());
    let s = raw.trim();
    let s = if s.is_empty() { default } else { s };
    s.parse::<SocketAddr>().map_err(|e| ConfigError::InvalidValue {
        var,
        reason: format!("expected socket address (e.g. 0.0.0.0:8090), got '{raw}': {e}"),
    })
}

/// Development-safe server security config. The server binary (stage 04) uses
/// PlaintextDevOnly so the binary can start without certs; override via env/config
/// in staging/production by extending this function in stage 04+.
fn default_server_security() -> SecureTransportConfig {
    SecureTransportConfig {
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
    }
}

// ── Tests ──────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    fn set_minimal_env() {
        // SAFETY: test-only env mutation; tests run in isolation (single-threaded or serialized).
        unsafe {
            std::env::set_var("GAME101_POSTGRES_DSN", "postgres://test:test@localhost/test");
        }
    }

    fn clear_env() {
        // SAFETY: test-only env mutation.
        unsafe {
            for var in &[
                "GAME101_NODE_ID",
                "GAME101_POSTGRES_DSN",
                "GAME101_REDIS_DSN",
                "GAME101_STANDALONE_IF_REDIS_UNAVAILABLE",
                "GAME101_BOT_MIN_DELAY_MS",
                "GAME101_BOT_MAX_DELAY_MS",
                "GAME101_ZENOH_CONFIG_PATH",
                "GAME101_HEALTH_HTTP_ADDR",
            ] {
                std::env::remove_var(var);
            }
        }
    }

    #[serial]
    #[test]
    fn minimal_config_loads_from_env() {
        clear_env();
        set_minimal_env();
        let cfg = ServerConfig::from_env().unwrap();
        assert!(!cfg.node_id.is_empty());
        assert!(cfg.redis.is_none());
        assert!(cfg.runtime.standalone_if_redis_unavailable);
        assert_eq!(cfg.runtime.bot_min_delay_ms, 1_000);
    }

    #[serial]
    #[test]
    fn missing_postgres_dsn_is_error() {
        clear_env();
        let result = ServerConfig::from_env();
        assert!(matches!(result, Err(ConfigError::MissingEnvVar("GAME101_POSTGRES_DSN"))));
    }

    #[serial]
    #[test]
    fn redis_dsn_optional() {
        clear_env();
        set_minimal_env();
        // SAFETY: test-only env mutation.
        unsafe { std::env::set_var("GAME101_REDIS_DSN", "redis://localhost:6379"); }
        let cfg = ServerConfig::from_env().unwrap();
        assert!(cfg.redis.is_some());
        clear_env();
    }

    #[serial]
    #[test]
    fn standalone_mode_defaults_to_true_without_env() {
        clear_env();
        set_minimal_env();
        let cfg = ServerConfig::from_env().unwrap();
        assert!(cfg.runtime.standalone_if_redis_unavailable);
    }

    #[serial]
    #[test]
    fn standalone_mode_can_be_disabled() {
        clear_env();
        set_minimal_env();
        // SAFETY: test-only env mutation.
        unsafe { std::env::set_var("GAME101_STANDALONE_IF_REDIS_UNAVAILABLE", "false"); }
        let cfg = ServerConfig::from_env().unwrap();
        assert!(!cfg.runtime.standalone_if_redis_unavailable);
        clear_env();
    }

    #[serial]
    #[test]
    fn bot_delays_read_from_env() {
        clear_env();
        set_minimal_env();
        // SAFETY: test-only env mutation.
        unsafe {
            std::env::set_var("GAME101_BOT_MIN_DELAY_MS", "500");
            std::env::set_var("GAME101_BOT_MAX_DELAY_MS", "2000");
        }
        let cfg = ServerConfig::from_env().unwrap();
        assert_eq!(cfg.runtime.bot_min_delay_ms, 500);
        assert_eq!(cfg.runtime.bot_max_delay_ms, 2000);
        clear_env();
    }

    #[serial]
    #[test]
    fn redacted_summary_does_not_contain_dsn() {
        clear_env();
        set_minimal_env();
        let cfg = ServerConfig::from_env().unwrap();
        let summary = cfg.redacted_summary();
        assert!(!summary.contains("postgres://"));
        assert!(!summary.contains("test:test"));
        clear_env();
    }

    #[serial]
    #[test]
    fn node_id_can_be_set_explicitly() {
        clear_env();
        set_minimal_env();
        // SAFETY: test-only env mutation.
        unsafe { std::env::set_var("GAME101_NODE_ID", "my-custom-node"); }
        let cfg = ServerConfig::from_env().unwrap();
        assert_eq!(cfg.node_id, "my-custom-node");
        clear_env();
    }

    #[serial]
    #[test]
    fn health_http_addr_defaults_to_8090() {
        clear_env();
        set_minimal_env();
        let cfg = ServerConfig::from_env().unwrap();
        assert_eq!(
            cfg.health_http_listen,
            "0.0.0.0:8090".parse::<std::net::SocketAddr>().unwrap()
        );
        clear_env();
    }
}
