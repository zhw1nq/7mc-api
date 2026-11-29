mod core;
mod features;
mod routes;
mod state;

use anyhow::Result;
use mimalloc::MiMalloc;
use tokio::net::TcpListener;

use crate::core::config::AppConfig;
use crate::core::{db, logger};
use crate::state::AppState;

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

#[tokio::main]
async fn main() -> Result<()> {
    let config = AppConfig::from_env()?;
    logger::init(config.is_production(), &config.app_name);

    let pool = db::connect(&config).await?;
    let latency_ms = db::ping(&pool).await?;
    tracing::info!(latency_ms, "Connected to MariaDB");

    let bind_addr = config.bind_addr();
    let app_name = config.app_name.clone();
    let app_env = config.app_env.clone();
    let state = AppState::new(config, pool.clone());
    let app = routes::build_router(state);

    let listener = TcpListener::bind(&bind_addr).await?;
    tracing::info!(addr = %bind_addr, service = %app_name, env = %app_env, "Server started");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    pool.close().await;
    Ok(())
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
