use game101_server::config::ServerConfig;
use game101_server::gateway::ZenohGateway;
use game101_server::health::DependencyStatus;
use game101_server::health_http::spawn_health_http_server;
use game101_server::startup::{register_health_handler, run_startup};
use tracing::{error, info, warn};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let config = match ServerConfig::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("config error: {e}");
            std::process::exit(1);
        }
    };

    let ctx = match run_startup(config).await {
        Ok(c) => c,
        Err(e) => {
            error!(error = %e, "startup failed");
            std::process::exit(1);
        }
    };

    {
        let health = ctx.health_tx.borrow();
        if !ctx.config.runtime.standalone_if_redis_unavailable {
            if let DependencyStatus::Unavailable { .. } = &health.redis {
                error!("Redis unavailable and standalone fallback is disabled; aborting");
                std::process::exit(1);
            }
        }
    }

    // Open zenoh session.
    let zenoh_cfg = build_zenoh_config(&ctx.config)?;
    let zenoh_session = match zenoh::open(zenoh_cfg).await {
        Ok(s) => s,
        Err(e) => {
            error!(error = %e, "failed to open zenoh session");
            std::process::exit(1);
        }
    };
    info!(node_id = %ctx.config.node_id, "zenoh session opened");

    // Register health queryable.
    register_health_handler(&zenoh_session, ctx.health_tx.subscribe()).await?;

    // Start the RPC gateway.
    let gateway = ZenohGateway::new(
        ctx.config.node_id.clone(),
        zenoh_session,
        ctx.application.clone(),
    );
    gateway.start().await?;

    spawn_health_http_server(ctx.config.health_http_listen, ctx.health_tx.subscribe());

    info!(node_id = %ctx.config.node_id, "game101-server running; waiting for shutdown signal");

    tokio::signal::ctrl_c().await?;
    info!("shutdown signal received; stopping");

    Ok(())
}

fn build_zenoh_config(config: &ServerConfig) -> anyhow::Result<zenoh::Config> {
    use game101_transport::security::{SecureTransportMode, RuntimeEnvironment};

    if config.zenoh.security.environment == RuntimeEnvironment::Production
        && config.zenoh.security.mode == SecureTransportMode::PlaintextDevOnly
    {
        anyhow::bail!("plaintext transport forbidden in production");
    }

    let mut zconfig = if let Some(path) = &config.zenoh.config_path {
        zenoh::Config::from_file(path)
            .map_err(|e| anyhow::anyhow!("zenoh config file error: {e}"))?
    } else {
        zenoh::Config::default()
    };

    // Configure listen endpoints.
    if !config.zenoh.listen_endpoints.is_empty() {
        let items: Vec<String> = config.zenoh.listen_endpoints.iter()
            .map(|e| format!("\"{e}\""))
            .collect();
        let json = format!("[{}]", items.join(","));
        zconfig
            .insert_json5("listen/endpoints", &json)
            .map_err(|e| anyhow::anyhow!("zenoh config error: {e}"))?;
    }

    Ok(zconfig)
}
