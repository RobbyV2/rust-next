use axum::response::Json;
use rust_next_shared::CreatePayload;
use serde::Serialize;
use utoipa::ToSchema;

use super::{ErrorResponse, extract::ValidatedJson};

#[derive(Debug, Serialize, ToSchema)]
pub struct CreatedItem {
    pub id: u64,
    pub name: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CreateResponse {
    pub message: String,
    pub data: CreatedItem,
}

#[utoipa::path(
    post,
    path = "/api/create",
    operation_id = "create",
    request_body = CreatePayload,
    responses(
        (status = 200, body = CreateResponse),
        (status = 400, description = "Invalid payload", body = ErrorResponse)
    )
)]
pub(crate) async fn handler(
    ValidatedJson(CreatePayload { name }): ValidatedJson<CreatePayload>,
) -> Json<CreateResponse> {
    let name = name.trim().to_string();
    Json(CreateResponse {
        message: format!("Created: {name}"),
        data: CreatedItem { id: 1, name },
    })
}
