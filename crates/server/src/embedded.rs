use axum::{
    extract::Request,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "../../out/"]
struct FrontendAssets;

fn asset_response(path: &str, status: StatusCode) -> Option<Response> {
    let asset = FrontendAssets::get(path)?;
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let cache_control = if path.starts_with("_next/static/") {
        "public, max-age=31536000, immutable"
    } else if mime.type_() == "text" && mime.subtype() == "html" {
        "no-cache"
    } else {
        "public, max-age=3600"
    };

    let mut res = (status, asset.data).into_response();
    if let Ok(ct) = HeaderValue::from_str(mime.as_ref()) {
        res.headers_mut().insert(header::CONTENT_TYPE, ct);
    }
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(cache_control),
    );
    Some(res)
}

/// Serves Next.js static export files embedded inside the Rust binary.
pub(crate) async fn serve_embedded(req: Request) -> Response {
    let trimmed = req.uri().path().trim_start_matches('/');

    // 1. Exact file match (e.g. `_next/static/...`, `wasm/rust_next_wasm_bg.wasm`)
    if !trimmed.is_empty()
        && let Some(res) = asset_response(trimmed, StatusCode::OK)
    {
        return res;
    }

    // 2. Directory index match (e.g. `/` -> `index.html`, `/wasm` -> `wasm/index.html`)
    let index_path = if trimmed.is_empty() {
        "index.html".to_string()
    } else {
        format!("{}/index.html", trimmed.trim_end_matches('/'))
    };
    if let Some(res) = asset_response(&index_path, StatusCode::OK) {
        return res;
    }

    // 3. Static 404 page fallback
    asset_response("404.html", StatusCode::NOT_FOUND)
        .unwrap_or_else(|| StatusCode::NOT_FOUND.into_response())
}
