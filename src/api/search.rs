use axum::{extract::Query, http::StatusCode, response::Json};
use rust_next_shared::{SearchParams, Validate};
use serde::Serialize;
use utoipa::ToSchema;

use super::ErrorResponse;

#[derive(Debug, Serialize, ToSchema)]
pub struct SearchData {
    pub query: String,
    pub results: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SearchResponse {
    pub message: String,
    pub data: SearchData,
}

#[utoipa::path(
    get,
    path = "/api/search",
    operation_id = "search",
    params(("q" = Option<String>, Query, description = "Search query")),
    responses(
        (status = 200, body = SearchResponse),
        (status = 400, description = "Missing or empty query parameter", body = ErrorResponse)
    )
)]
pub(crate) async fn handler(
    Query(params): Query<SearchParams>,
) -> Result<Json<SearchResponse>, (StatusCode, Json<ErrorResponse>)> {
    params
        .validate()
        .map_err(|error| (StatusCode::BAD_REQUEST, Json(ErrorResponse { error })))?;
    let query = params.q.unwrap_or_default().trim().to_string();

    Ok(Json(SearchResponse {
        message: format!("Search results for: {query}"),
        data: SearchData {
            query,
            results: Vec::new(),
        },
    }))
}
