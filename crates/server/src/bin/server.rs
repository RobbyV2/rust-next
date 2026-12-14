use std::net::SocketAddr;

use clap::Parser;
use rust_next_api::AppState;
use rust_next_server::build_router;
use rust_next_server::config::{AppConfig, Cli, LogFormat, RuntimeMode};
use tracing::info;
use tracing_subscriber::{fmt, layer::SubscriberExt, util::SubscriberInitExt};

fn init_tracing(config: &AppConfig) {
    let registry = tracing_subscriber::registry().with(config.log_filter.clone());
    match config.log_format {
        LogFormat::Json => registry.with(fmt::layer().json()).init(),
        LogFormat::Pretty => registry.with(fmt::layer()).init(),
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::from_filename(".env.local");
    let _ = dotenvy::dotenv();

    let config = Cli::parse().into_config()?;
    init_tracing(&config);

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

    info!(
        "Rate limiting: {} req/s, burst {}",
        config.rate_limit_per_second, config.rate_limit_burst
    );

    #[cfg(feature = "tls")]
    if let Some(tls) = &config.tls {
        return serve_tls(&config, tls, listener, app).await;
    }

    info!("Listening on http://{addr}");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;

    info!("Server shutdown complete");
    Ok(())
}

/// HTTPS (HTTP/1.1 + HTTP/2), plus HTTP/3 on the same port when enabled, sharing one shutdown.
#[cfg(feature = "tls")]
async fn serve_tls(
    config: &AppConfig,
    tls: &rust_next_server::config::TlsConfig,
    listener: tokio::net::TcpListener,
    app: axum::Router,
) -> anyhow::Result<()> {
    use tokio::sync::watch;

    let cert = rust_next_server::tls::Certificate::load(&tls.cert, &tls.key)?;
    let local = listener.local_addr()?;
    let (stop, stopped) = watch::channel(false);
    let wait = |mut rx: watch::Receiver<bool>| async move {
        let _ = rx.wait_for(|stopped| *stopped).await;
    };
    tokio::spawn(async move {
        shutdown_signal().await;
        let _ = stop.send(true);
    });

    #[cfg(feature = "http3")]
    let (app, h3) = if tls.http3 {
        use axum::http::{HeaderValue, header};
        use tower_http::set_header::SetResponseHeaderLayer;

        let h3 = tokio::spawn(rust_next_server::http3::serve(
            local,
            app.clone(),
            cert.server_config(&[b"h3"])?,
            config.max_body_bytes.get(),
            wait(stopped.clone()),
        ));
        info!("Serving HTTP/3 on udp://{local}");
        let alt_svc = HeaderValue::from_str(&rust_next_server::http3::alt_svc(local.port()))?;
        let app = app.layer(SetResponseHeaderLayer::if_not_present(
            header::ALT_SVC,
            alt_svc,
        ));
        (app, Some(h3))
    } else {
        (app, None)
    };
    #[cfg(not(feature = "http3"))]
    let _ = config;

    info!("Listening on https://{local}");
    rust_next_server::tls::serve(
        listener,
        app,
        cert.server_config(&[b"h2", b"http/1.1"])?,
        wait(stopped),
    )
    .await?;

    #[cfg(feature = "http3")]
    if let Some(h3) = h3 {
        h3.await??;
    }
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
