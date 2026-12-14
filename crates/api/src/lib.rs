//! HTTP API: handlers, DTOs, the OpenAPI contract (`openapi.json`), ConnectRPC services
//! ([`rpc`]) and the plug-and-play ports ([`ports::store::DataStore`], [`ports::auth::AuthProvider`]).

pub(crate) mod create;
#[cfg(debug_assertions)]
pub(crate) mod env;
pub mod extract;
pub(crate) mod greet;
pub(crate) mod health;
pub(crate) mod hello;
pub mod openapi;
pub mod ports;
pub mod rpc;
pub(crate) mod search;
pub mod state;

use axum::{
    Router,
    routing::{get, post},
};
use serde::Serialize;
use utoipa::ToSchema;

pub use crate::state::AppState;

#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorResponse {
    pub error: String,
}

/// All `/api/*` routes (mount under `/api`).
pub fn routes(swagger_ui: bool) -> Router<AppState> {
    let router = Router::new()
        .route("/health", get(health::health))
        .route("/ready", get(health::ready))
        .route("/hello", get(hello::handler))
        .route("/greet/{name}", get(greet::handler))
        .route("/search", get(search::handler))
        .route("/create", post(create::handler));

    #[cfg(debug_assertions)]
    let router = router.route("/env", get(env::handler));

    router.merge(openapi::routes(swagger_ui))
}
