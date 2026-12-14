use axum::{
    Router,
    http::header,
    response::{Html, IntoResponse, Json},
    routing::get,
};
use utoipa::OpenApi;

use crate::state::AppState;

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
        title = "rust-next",
        version = env!("CARGO_PKG_VERSION"),
        description = env!("CARGO_PKG_DESCRIPTION"),
    )
)]
struct ApiDoc;

/// Development-only endpoints, merged into the spec in debug builds only.
#[cfg(debug_assertions)]
#[derive(OpenApi)]
#[openapi(
    paths(super::env::handler),
    components(schemas(super::env::EnvData, super::env::EnvResponse))
)]
struct DevApiDoc;

/// The OpenAPI document for this build (debug builds include dev-only endpoints).
pub fn spec() -> utoipa::openapi::OpenApi {
    #[cfg_attr(not(debug_assertions), allow(unused_mut))]
    let mut doc = ApiDoc::openapi();
    #[cfg(debug_assertions)]
    doc.merge(DevApiDoc::openapi());
    doc
}

/// Pretty JSON exactly as committed in `crates/api/openapi.json` (trailing newline included).
pub fn spec_json() -> String {
    let mut json = spec()
        .to_pretty_json()
        .expect("OpenAPI document serializes");
    json.push('\n');
    json
}

pub fn routes(swagger_ui: bool) -> Router<AppState> {
    let router = Router::new().route("/openapi.json", get(openapi_json));

    if swagger_ui {
        tracing::info!("Swagger UI enabled at /api/swagger-ui");
        router
            .route("/swagger-ui", get(swagger_ui_page))
            .route("/swagger-ui/", get(swagger_ui_page))
            .route("/swagger-ui/init.js", get(swagger_ui_init))
    } else {
        router
    }
}

async fn openapi_json() -> impl IntoResponse {
    Json(spec())
}

// Swagger UI is loaded from a pinned swagger-ui-dist release with Subresource Integrity, so
// the browser refuses any byte that differs from the audited file. Serving it this way
// (instead of `utoipa-swagger-ui`) removes a build script that downloads and unzips Swagger UI
// on every cold build, plus its zip/flate/url dependency tree. To upgrade: bump the version
// and recompute both hashes, e.g.
//   curl -sL https://cdn.jsdelivr.net/npm/swagger-ui-dist@VER/swagger-ui.css \
//     | openssl dgst -sha384 -binary | openssl base64 -A
const SWAGGER_UI_HTML: &str = r#"<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <title>rust-next API</title>
    <link
      rel="stylesheet"
      href="https://cdn.jsdelivr.net/npm/swagger-ui-dist@5.36.0/swagger-ui.css"
      integrity="sha384-z/AtSaOHGn5MJ5auAHXUypohywlIWLBZo1jeGmhdpVIbCnFhxAH92cwdV41oyINc"
      crossorigin="anonymous"
    />
  </head>
  <body>
    <div id="swagger-ui"></div>
    <script
      src="https://cdn.jsdelivr.net/npm/swagger-ui-dist@5.36.0/swagger-ui-bundle.js"
      integrity="sha384-fUpRgC19yPykTqzdrUbdAg8NTiu16NEKf9U12J+IJWCg8/1mEI8f2+PEIz60Wyd+"
      crossorigin="anonymous"
    ></script>
    <script src="/api/swagger-ui/init.js"></script>
  </body>
</html>
"#;

const SWAGGER_UI_INIT: &str = "window.ui = SwaggerUIBundle({ url: '/api/openapi.json', dom_id: '#swagger-ui', deepLinking: true })\n";

async fn swagger_ui_page() -> Html<&'static str> {
    Html(SWAGGER_UI_HTML)
}

async fn swagger_ui_init() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        SWAGGER_UI_INIT,
    )
}

#[cfg(test)]
mod tests {
    use super::spec_json;

    /// `crates/api/openapi.json` is the committed API contract the frontend types are generated
    /// from. This keeps it in sync with the handlers without a separate CI build:
    /// run `just src gen-api` (or `UPDATE_OPENAPI=1 cargo test -p rust-next-api`) to refresh it.
    #[test]
    #[cfg_attr(
        not(debug_assertions),
        ignore = "the contract is generated from debug builds (includes dev-only endpoints)"
    )]
    fn openapi_contract_is_up_to_date() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/openapi.json");
        let generated = spec_json();
        if std::env::var_os("UPDATE_OPENAPI").is_some() {
            std::fs::write(path, &generated).expect("write openapi.json");
            return;
        }
        let committed = std::fs::read_to_string(path).unwrap_or_default();
        assert!(
            committed == generated,
            "crates/api/openapi.json is out of date: run `just src gen-api`"
        );
    }

    #[test]
    fn swagger_ui_assets_are_pinned_with_integrity() {
        let html = super::SWAGGER_UI_HTML;
        assert_eq!(html.matches("integrity=\"sha384-").count(), 2);
        assert!(!html.contains("swagger-ui-dist@5/"), "pin an exact version");
    }
}
