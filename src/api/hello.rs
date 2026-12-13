use axum::response::Json;
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct HelloData {
    pub status: String,
    pub version: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct HelloResponse {
    pub message: String,
    pub data: HelloData,
}

#[utoipa::path(
    get,
    path = "/api/hello",
    operation_id = "hello",
    responses((status = 200, body = HelloResponse))
)]
pub(crate) async fn handler() -> Json<HelloResponse> {
    Json(HelloResponse {
        message: "Hello from Rust API!".into(),
        data: HelloData {
            status: "success".into(),
            version: env!("CARGO_PKG_VERSION").into(),
        },
    })
}
