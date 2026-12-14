use axum::{extract::Path, response::Json};
use rust_next_shared::format_greeting;
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct GreetResponse {
    pub message: String,
}

#[utoipa::path(
    get,
    path = "/api/greet/{name}",
    operation_id = "greet",
    params(("name" = String, Path, description = "Name to greet")),
    responses((status = 200, body = GreetResponse))
)]
pub(crate) async fn handler(Path(name): Path<String>) -> Json<GreetResponse> {
    Json(GreetResponse {
        message: format_greeting(&name),
    })
}
