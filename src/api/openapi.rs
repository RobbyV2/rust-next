use axum::{Router, response::IntoResponse, response::Json, routing::get};
use utoipa::OpenApi;

use crate::state::AppState;

#[cfg(debug_assertions)]
#[derive(OpenApi)]
#[openapi(
    paths(
        super::health::health,
        super::health::ready,
        super::hello::handler,
        super::greet::handler,
        super::search::handler,
        super::create::handler,
        super::env::handler,
    ),
    components(schemas(
        super::ErrorResponse,
        super::health::HealthResponse,
        super::health::ReadyResponse,
        super::hello::HelloData,
        super::hello::HelloResponse,
        super::greet::GreetResponse,
        rust_next_shared::SearchParams,
        super::search::SearchData,
        super::search::SearchResponse,
        rust_next_shared::CreatePayload,
        super::create::CreatedItem,
        super::create::CreateResponse,
        super::env::EnvData,
        super::env::EnvResponse,
    )),
    info(
        title = env!("CARGO_PKG_NAME"),
        version = env!("CARGO_PKG_VERSION"),
        description = env!("CARGO_PKG_DESCRIPTION"),
    )
)]
pub struct ApiDoc;

#[cfg(not(debug_assertions))]
#[derive(OpenApi)]
#[openapi(
    paths(
        super::health::health,
        super::health::ready,
        super::hello::handler,
        super::greet::handler,
        super::search::handler,
        super::create::handler,
    ),
    components(schemas(
        super::ErrorResponse,
        super::health::HealthResponse,
        super::health::ReadyResponse,
        super::hello::HelloData,
        super::hello::HelloResponse,
        super::greet::GreetResponse,
        rust_next_shared::SearchParams,
        super::search::SearchData,
        super::search::SearchResponse,
        rust_next_shared::CreatePayload,
        super::create::CreatedItem,
        super::create::CreateResponse,
    )),
    info(
        title = env!("CARGO_PKG_NAME"),
        version = env!("CARGO_PKG_VERSION"),
        description = env!("CARGO_PKG_DESCRIPTION"),
    )
)]
pub struct ApiDoc;

pub fn routes(swagger_ui: bool) -> Router<AppState> {
    let router = Router::new().route("/openapi.json", get(openapi_json));

    if swagger_ui {
        use utoipa_swagger_ui::SwaggerUi;
        tracing::info!("Swagger UI enabled at /api/swagger-ui");
        router.merge(SwaggerUi::new("/swagger-ui").url("/api/openapi.json", ApiDoc::openapi()))
    } else {
        router
    }
}

async fn openapi_json() -> impl IntoResponse {
    Json(ApiDoc::openapi())
}
