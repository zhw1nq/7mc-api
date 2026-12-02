pub mod features;
pub mod infra;
pub mod routes;
pub mod web;

use std::net::SocketAddr;

use anyhow::{Context, Result, bail};
use tokio::net::{TcpListener, TcpSocket};

use crate::infra::config::AppConfig;
use crate::infra::redis::RedisStore;
use crate::infra::state::AppState;
use crate::infra::{db, http, logger};

enum CliAction {
    Serve,
    MigrateRun,
    MigrateStatus,
    MigrateRevert,
}

pub async fn run() -> Result<()> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let action = parse_cli_action()?;
    let config = AppConfig::from_env()?;
    let _log_guard = logger::init(config.is_production(), &config.app_name, &config.logging)?;

    let pool = db::connect(&config).await?;
    let latency_ms = db::ping(&pool).await?;
    tracing::info!(latency_ms, "Connected to MariaDB");

    match action {
        CliAction::Serve => run_server(config, pool).await?,
        CliAction::MigrateRun => {
            db::migrate(&pool).await?;
            tracing::info!("Migrations applied successfully");
            pool.close().await;
        }
        CliAction::MigrateStatus => {
            let entries = db::migration_status(&pool).await?;
            for entry in entries {
                let state = if entry.applied { "applied" } else { "pending" };
                tracing::info!(
                    version = entry.version,
                    description = %entry.description,
                    state,
                    "Migration"
                );
            }
            pool.close().await;
        }
        CliAction::MigrateRevert => {
            if let Some(version) = db::revert_last_migration(&pool).await? {
                tracing::info!(version, "Reverted migration");
            } else {
                tracing::info!("No applied migrations to revert");
            }
            pool.close().await;
        }
    }

    Ok(())
}

fn parse_cli_action() -> Result<CliAction> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => Ok(CliAction::Serve),
        [cmd] if cmd == "migrate" => Ok(CliAction::MigrateRun),
        [cmd, sub] if cmd == "migrate" && sub == "run" => Ok(CliAction::MigrateRun),
        [cmd, sub] if cmd == "migrate" && sub == "status" => Ok(CliAction::MigrateStatus),
        [cmd, sub] if cmd == "migrate" && sub == "revert" => Ok(CliAction::MigrateRevert),
        _ => bail!("Unknown command. Usage: 7mc-api [migrate [run|status|revert]]"),
    }
}

async fn run_server(config: AppConfig, pool: sqlx::MySqlPool) -> Result<()> {
    let redis = RedisStore::build(&config)?;
    let redis_latency_ms = redis.connect().await?;
    tracing::info!(latency_ms = redis_latency_ms, "Connected to Redis");

    let http_client = http::build_client(&config)?;
    let proxy_http_client = http::build_proxy_client(&config)?;
    let bind_addr = config.bind_addr();
    let app_name = config.app_name.clone();
    let app_env = config.app_env.clone();
    let app_modes = config.mode_labels().join(",");
    let state = AppState::new(
        config,
        pool.clone(),
        redis.clone(),
        http_client,
        proxy_http_client,
    );
    crate::web::dev_skip::warn_if_enabled(&state.config);
    let discord = state.discord.clone();
    if state.config.is_public() || state.config.is_internal() {
        discord.start_gateway().await;
    }

    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let (cs2_bridge_layer, cs2_bridge_io, reaper_handle) = if state.config.is_websocket() {
        let (layer, io) = features::cs2_bridge::gateway::build_gateway(state.cs2_bridge.clone());
        let handle =
            features::cs2_bridge::gateway::spawn_reaper(state.cs2_bridge.clone(), shutdown_rx);
        (Some(layer), Some(io), Some(handle))
    } else {
        (None, None, None)
    };

    let app = routes::build_router(state, cs2_bridge_layer);

    let listener = bind_listener(&bind_addr).await?;
    tracing::info!(
        addr = %bind_addr,
        service = %app_name,
        env = %app_env,
        modes = %app_modes,
        "Server started"
    );

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;

    let _ = shutdown_tx.send(true);
    if let Some(handle) = reaper_handle {
        let _ = handle.await;
    }
    if let Some(io) = cs2_bridge_io {
        io.close().await;
    }
    discord.stop_gateway().await;
    redis.close().await;
    pool.close().await;
    Ok(())
}

async fn bind_listener(bind_addr: &str) -> Result<TcpListener> {
    let addr = tokio::net::lookup_host(bind_addr)
        .await?
        .next()
        .context("Failed to resolve bind address")?;

    let socket = if addr.is_ipv4() {
        TcpSocket::new_v4()?
    } else {
        TcpSocket::new_v6()?
    };

    socket.set_reuseaddr(true)?;
    socket.bind(addr)?;
    let listener = socket.listen(2048)?;
    Ok(listener)
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }

    tracing::info!("Shutdown signal received");
}
