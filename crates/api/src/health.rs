use axum::{Json, extract::State, http::StatusCode};
use serde::Serialize;
use utoipa::ToSchema;

use super::ErrorResponse;
use crate::state::AppState;

#[derive(Debug, Serialize, ToSchema)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReadyResponse {
    pub status: String,
    pub store: String,
}

#[utoipa::path(
    get,
    path = "/api/health",
    operation_id = "health",
    responses((status = 200, body = HealthResponse))
)]
pub(crate) async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".into(),
        version: env!("CARGO_PKG_VERSION").into(),
    })
}

#[utoipa::path(
    get,
    path = "/api/ready",
    operation_id = "ready",
    responses(
        (status = 200, body = ReadyResponse),
        (status = 503, description = "Data store not ready", body = ErrorResponse)
    )
)]
pub(crate) async fn ready(
    State(state): State<AppState>,
) -> Result<Json<ReadyResponse>, (StatusCode, Json<ErrorResponse>)> {
    state.store.health_check().await.map_err(|err| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(ErrorResponse {
                error: err.to_string(),
            }),
        )
    })?;

    Ok(Json(ReadyResponse {
        status: "ready".into(),
        store: state.store.name().into(),
    }))
}
