use std::net::SocketAddr;

use clap::Parser;
use rust_next::config::{AppConfig, CliOverrides, LogFormat, RuntimeMode};
use rust_next::server::build_router;
use rust_next::state::AppState;
use tracing::info;

fn init_tracing(format: LogFormat) {
    let filter =
        tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    match format {
        LogFormat::Json => {
            tracing_subscriber::fmt()
                .json()
                .with_env_filter(filter)
                .init();
        }
        LogFormat::Pretty => {
            tracing_subscriber::fmt().with_env_filter(filter).init();
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::from_filename(".env.local");
    let _ = dotenvy::dotenv();

    let cli = CliOverrides::parse();
    let config = AppConfig::load(&cli)?;
    init_tracing(config.log_format);

    // Plug-and-play integration point: swap in any DataStore (Postgres/SQLx, SQLite,
    // MongoDB, Redis, SpacetimeDB, etc.) and AuthProvider (JWT, sessions, Clerk, etc.):
    //
    //   let state = AppState::default()
    //       .with_store(my_store)
    //       .with_auth(my_auth_provider);
    let state = AppState::default();

    let app = build_router(&config, state)?;

    let addr = config.addr();
    let listener = tokio::net::TcpListener::bind(&addr).await?;

    match &config.mode {
        #[cfg(feature = "embed-frontend")]
        RuntimeMode::Full { .. } => {
            info!("Starting rust-next server [mode: single-binary embedded frontend]");
        }
        #[cfg(not(feature = "embed-frontend"))]
        RuntimeMode::Full { proxy_target } => {
            info!("Starting rust-next server [mode: full]");
            info!("Proxying frontend requests to {}", proxy_target.as_str());
        }
        RuntimeMode::ApiOnly => {
            info!("Starting rust-next server [mode: api-only]");
        }
    }

    info!("Listening on http://{addr}");
    info!(
        "Rate limiting: {} req/s, burst {}",
        config.rate_limit_per_second, config.rate_limit_burst
    );

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;

    info!("Server shutdown complete");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => info!("Received Ctrl+C, shutting down..."),
        _ = terminate => info!("Received SIGTERM, shutting down..."),
    }
}
