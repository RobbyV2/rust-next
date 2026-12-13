use axum::response::Json;
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct EnvData {
    pub app_mode: String,
    pub host: String,
    pub server_port: String,
    pub rust_log: String,
    pub secret_key_configured: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EnvResponse {
    pub message: String,
    pub data: EnvData,
}

fn env(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| "not set".into())
}

/// Development-only diagnostics endpoint (not compiled into release builds).
#[utoipa::path(
    get,
    path = "/api/env",
    operation_id = "env",
    responses((status = 200, body = EnvResponse))
)]
pub(crate) async fn handler() -> Json<EnvResponse> {
    let secret_key_configured = std::env::var("SECRET_KEY")
        .map(|v| !v.is_empty())
        .unwrap_or(false);

    Json(EnvResponse {
        message: "Environment variables from Rust".into(),
        data: EnvData {
            app_mode: env("APP_MODE"),
            host: env("HOST"),
            server_port: env("SERVER_PORT"),
            rust_log: env("RUST_LOG"),
            secret_key_configured,
        },
    })
}
