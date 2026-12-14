use std::sync::Arc;

use axum::{
    Router,
    http::{HeaderName, HeaderValue, Method, StatusCode, header},
    middleware,
    routing::get,
};
#[cfg(not(feature = "embed-frontend"))]
use axum::{
    body::Body,
    extract::Request,
    response::{IntoResponse, Response},
};
#[cfg(not(feature = "embed-frontend"))]
use hyper_util::client::legacy::{Client, connect::HttpConnector};
#[cfg(not(feature = "embed-frontend"))]
use hyper_util::rt::TokioExecutor;
use rust_next_api::AppState;
use tower_http::{
    compression::CompressionLayer,
    cors::{AllowOrigin, Any, CorsLayer},
    limit::RequestBodyLimitLayer,
    request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer},
    set_header::SetResponseHeaderLayer,
    timeout::TimeoutLayer,
    trace::TraceLayer,
};

#[cfg(not(feature = "embed-frontend"))]
use crate::config::ProxyTarget;
use crate::config::{AppConfig, CorsPolicy, RuntimeMode};
use crate::rate_limit::{self, RateLimiter};

#[cfg(not(feature = "embed-frontend"))]
type ProxyClient = Client<HttpConnector, Body>;

#[cfg(debug_assertions)]
fn is_local_dev_origin(origin: &HeaderValue, _parts: &axum::http::request::Parts) -> bool {
    let Ok(raw) = origin.to_str() else {
        return false;
    };
    let Ok(uri) = raw.parse::<hyper::Uri>() else {
        return false;
    };
    matches!(uri.scheme_str(), Some("http"))
        && matches!(uri.host(), Some("localhost" | "127.0.0.1"))
}

fn build_cors_layer(policy: &CorsPolicy) -> Option<CorsLayer> {
    let base = || {
        CorsLayer::new()
            .allow_methods([
                Method::GET,
                Method::POST,
                Method::PUT,
                Method::DELETE,
                Method::PATCH,
                Method::OPTIONS,
            ])
            .allow_headers([
                header::CONTENT_TYPE,
                header::AUTHORIZATION,
                header::ACCEPT,
                header::UPGRADE,
                header::CONNECTION,
                HeaderName::from_static("sec-websocket-key"),
                HeaderName::from_static("sec-websocket-version"),
                HeaderName::from_static("sec-websocket-protocol"),
                // ConnectRPC / gRPC-Web request headers
                HeaderName::from_static("connect-protocol-version"),
                HeaderName::from_static("connect-timeout-ms"),
                HeaderName::from_static("grpc-timeout"),
                HeaderName::from_static("x-grpc-web"),
                HeaderName::from_static("x-user-agent"),
            ])
            .expose_headers([
                HeaderName::from_static("grpc-status"),
                HeaderName::from_static("grpc-message"),
                HeaderName::from_static("grpc-status-details-bin"),
            ])
    };

    match policy {
        CorsPolicy::Disabled => None,
        CorsPolicy::PermissiveNoCredentials => Some(base().allow_origin(Any)),
        CorsPolicy::AllowList(origins) => Some(
            base()
                .allow_origin(AllowOrigin::list(origins.clone()))
                .allow_credentials(true),
        ),
        #[cfg(debug_assertions)]
        CorsPolicy::LocalDev => Some(
            base()
                .allow_origin(AllowOrigin::predicate(is_local_dev_origin))
                .allow_credentials(true),
        ),
    }
}

pub fn build_router(config: &AppConfig, state: AppState) -> anyhow::Result<Router> {
    let limiter = Arc::new(RateLimiter::new(
        config.rate_limit_per_second,
        config.rate_limit_burst,
        config.trusted_proxies.clone(),
    ));

    // `/api` (REST + OpenAPI) and `/rpc` (ConnectRPC: Connect, gRPC, gRPC-Web) share the body
    // limit, timeout and per-client rate limit; the frontend fallback below gets none of them.
    let router = Router::new()
        .nest(
            "/api",
            rust_next_api::routes(config.swagger_ui).with_state(state),
        )
        .nest_service("/rpc", rust_next_api::rpc::service())
        .layer(RequestBodyLimitLayer::new(config.max_body_bytes.get()))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            config.request_timeout,
        ))
        .layer(middleware::from_fn_with_state(limiter, rate_limit::limit));

    let router = match &config.mode {
        #[cfg(feature = "embed-frontend")]
        RuntimeMode::Full { .. } => router.fallback(get(crate::embedded::serve_embedded)),
        #[cfg(not(feature = "embed-frontend"))]
        RuntimeMode::Full { proxy_target } => {
            let target = Arc::new(proxy_target.clone());
            // Build the client once and reuse its connection pool across every proxied
            // request instead of allocating a fresh pool per request.
            let client: ProxyClient = Client::builder(TokioExecutor::new()).build_http();

            // Mount dev-only HMR and Next.js overlay routes exclusively in debug builds;
            // they are completely absent from release binaries by construction.
            #[cfg(debug_assertions)]
            let router = mount_dev_proxy_routes(router, Arc::clone(&target), client.clone());

            // Axum's `get(...)` method router only accepts GET and HEAD by construction
            // and automatically responds 405 Method Not Allowed for all other methods.
            router.fallback(get(move |req| {
                let target = Arc::clone(&target);
                let client = client.clone();
                async move { proxy_page(target, client, req).await }
            }))
        }
        RuntimeMode::ApiOnly => router,
    };

    let x_request_id = HeaderName::from_static("x-request-id");

    let router = router
        .layer(CompressionLayer::new())
        .layer(SetResponseHeaderLayer::if_not_present(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::REFERRER_POLICY,
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("permissions-policy"),
            HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
        ))
        .layer(PropagateRequestIdLayer::new(x_request_id.clone()))
        .layer(
            TraceLayer::new_for_http().make_span_with(|req: &axum::extract::Request| {
                let request_id = req
                    .headers()
                    .get("x-request-id")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("-");
                tracing::info_span!(
                    "http_request",
                    method = %req.method(),
                    path = %req.uri().path(),
                    request_id = %request_id,
                )
            }),
        )
        .layer(SetRequestIdLayer::new(x_request_id, MakeRequestUuid));

    Ok(match build_cors_layer(&config.cors) {
        Some(cors) => router.layer(cors),
        None => router,
    })
}

#[cfg(not(feature = "embed-frontend"))]
fn prepare_proxied_request(target: &ProxyTarget, req: &mut Request) -> Result<(), StatusCode> {
    let path_query = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or(req.uri().path());

    *req.uri_mut() = target.build_uri(path_query)?;

    // Strip hop-by-hop proxy headers and pin Host to the validated frontend authority.
    let headers = req.headers_mut();
    headers.remove(header::PROXY_AUTHORIZATION);
    headers.remove(header::PROXY_AUTHENTICATE);
    headers.remove(header::TE);
    headers.remove(header::TRAILER);
    headers.insert(header::HOST, target.host_header());
    Ok(())
}

/// Proxies standard GET/HEAD page traffic to Next.js.
/// Refuses React Server Action (`Next-Action`) probes and protocol upgrades.
#[cfg(not(feature = "embed-frontend"))]
async fn proxy_page(target: Arc<ProxyTarget>, client: ProxyClient, mut req: Request) -> Response {
    if req.headers().contains_key("next-action") || req.headers().contains_key(header::UPGRADE) {
        return StatusCode::NOT_FOUND.into_response();
    }
    if let Err(status) = prepare_proxied_request(&target, &mut req) {
        return status.into_response();
    }

    match client.request(req).await {
        Ok(response) => response.into_response(),
        Err(e) => {
            tracing::error!("Proxy error: {e}");
            (StatusCode::BAD_GATEWAY, "Frontend server not available").into_response()
        }
    }
}

#[cfg(all(debug_assertions, not(feature = "embed-frontend")))]
mod dev_proxy {
    use std::sync::Arc;
    use std::time::Duration;

    use axum::{
        Router,
        extract::Request,
        http::StatusCode,
        response::{IntoResponse, Response},
        routing::{any, get},
    };
    use hyper::upgrade::OnUpgrade;
    use hyper_util::rt::TokioIo;

    use super::{ProxyClient, prepare_proxied_request};
    use crate::config::ProxyTarget;

    pub(super) const DEV_HMR: [&str; 2] = ["/_next/hmr", "/_next/webpack-hmr"];
    pub(super) const DEV_ENDPOINTS: [&str; 9] = [
        "/__nextjs_attach-nodejs-inspector",
        "/__nextjs_devtools_config",
        "/__nextjs_disable_dev_indicator",
        "/__nextjs_launch-editor",
        "/__nextjs_original-stack-frame",
        "/__nextjs_original-stack-frames",
        "/__nextjs_restart_dev",
        "/__nextjs_server_status",
        "/__nextjs_source-map",
    ];

    #[cfg(not(test))]
    pub(super) const UPGRADE_WAIT: Duration = Duration::from_secs(5);
    #[cfg(test)]
    pub(super) const UPGRADE_WAIT: Duration = Duration::from_millis(200);

    pub(super) fn mount_dev_proxy_routes(
        mut router: Router,
        target: Arc<ProxyTarget>,
        client: ProxyClient,
    ) -> Router {
        for path in DEV_HMR {
            let target = Arc::clone(&target);
            let client = client.clone();
            router = router.route(
                path,
                get(move |req| {
                    let target = Arc::clone(&target);
                    let client = client.clone();
                    async move { proxy_hmr_upgrade(target, client, req).await }
                }),
            );
        }

        for path in DEV_ENDPOINTS {
            let target = Arc::clone(&target);
            let client = client.clone();
            router = router.route(
                path,
                any(move |req| {
                    let target = Arc::clone(&target);
                    let client = client.clone();
                    async move { proxy_dev_endpoint(target, client, req).await }
                }),
            );
        }

        router
    }

    async fn proxy_dev_endpoint(
        target: Arc<ProxyTarget>,
        client: ProxyClient,
        mut req: Request,
    ) -> Response {
        if req.headers().contains_key("next-action") {
            return StatusCode::NOT_FOUND.into_response();
        }
        if let Err(status) = prepare_proxied_request(&target, &mut req) {
            return status.into_response();
        }
        match client.request(req).await {
            Ok(response) => response.into_response(),
            Err(e) => {
                tracing::error!("Dev proxy error: {e}");
                (StatusCode::BAD_GATEWAY, "Frontend server not available").into_response()
            }
        }
    }

    pub(super) async fn proxy_hmr_upgrade(
        target: Arc<ProxyTarget>,
        client: ProxyClient,
        mut req: Request,
    ) -> Response {
        if let Err(status) = prepare_proxied_request(&target, &mut req) {
            return status.into_response();
        }

        let client_upgrade = req.extensions_mut().remove::<OnUpgrade>();
        let sent = client.request(req);
        let answered = match client_upgrade {
            Some(_) => match tokio::time::timeout(UPGRADE_WAIT, sent).await {
                Ok(answered) => answered,
                Err(_) => return StatusCode::GATEWAY_TIMEOUT.into_response(),
            },
            None => sent.await,
        };

        match answered {
            Ok(mut response) => {
                if response.status() == StatusCode::SWITCHING_PROTOCOLS
                    && let Some(client_upgrade) = client_upgrade
                {
                    let backend_upgrade = hyper::upgrade::on(&mut response);
                    tokio::spawn(async move {
                        match (client_upgrade.await, backend_upgrade.await) {
                            (Ok(client_io), Ok(backend_io)) => {
                                let mut client_io = TokioIo::new(client_io);
                                let mut backend_io = TokioIo::new(backend_io);
                                let _ =
                                    tokio::io::copy_bidirectional(&mut client_io, &mut backend_io)
                                        .await;
                            }
                            (Err(e), _) | (_, Err(e)) => tracing::error!("Upgrade error: {e}"),
                        }
                    });
                }
                response.into_response()
            }
            Err(e) => {
                tracing::error!("HMR proxy error: {e}");
                (StatusCode::BAD_GATEWAY, "Frontend server not available").into_response()
            }
        }
    }
}

#[cfg(all(debug_assertions, not(feature = "embed-frontend")))]
use dev_proxy::mount_dev_proxy_routes;

#[cfg(all(test, not(feature = "embed-frontend")))]
mod tests {
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};
    use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
    use std::time::Duration;

    use axum::extract::ConnectInfo;
    use tower::ServiceExt;

    use super::*;
    use crate::client_ip::TrustedProxies;
    use crate::config::LogFormat;

    fn req(method: &str, path: &str, headers: &[(&str, &str)]) -> Request {
        let mut builder = Request::builder().method(method).uri(path);
        for (k, v) in headers {
            builder = builder.header(*k, *v);
        }
        let mut r = builder.body(Body::empty()).expect("request");
        r.extensions_mut().insert(ConnectInfo(SocketAddr::new(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            12345,
        )));
        r
    }

    fn test_config(proxy_url: &str) -> AppConfig {
        AppConfig {
            mode: RuntimeMode::Full {
                proxy_target: ProxyTarget::parse(proxy_url).expect("valid target"),
            },
            host: "127.0.0.1".into(),
            server_port: 3000,
            database_url: None,
            cors: CorsPolicy::Disabled,
            trusted_proxies: TrustedProxies::None,
            log_format: LogFormat::Pretty,
            log_filter: Default::default(),
            swagger_ui: false,
            rate_limit_per_second: NonZeroU64::new(10).expect("nonzero"),
            rate_limit_burst: NonZeroU32::new(10).expect("nonzero"),
            request_timeout: Duration::from_secs(5),
            max_body_bytes: NonZeroUsize::new(1024 * 1024).expect("nonzero"),
            #[cfg(feature = "tls")]
            tls: None,
        }
    }

    #[tokio::test]
    async fn router_enforces_page_methods_probes_and_observability_headers() {
        let app =
            build_router(&test_config("http://127.0.0.1:1"), AppState::default()).expect("router");

        // Non-GET/HEAD methods to pages are rejected with 405 by Axum's `get(...)` router.
        for method in ["POST", "PUT", "DELETE", "PATCH"] {
            let res = app
                .clone()
                .oneshot(req(method, "/", &[]))
                .await
                .expect("response");
            assert_eq!(res.status(), StatusCode::METHOD_NOT_ALLOWED);
        }

        // Next-Action probes and arbitrary protocol upgrades are refused with 404.
        for probe in [
            req("GET", "/", &[("next-action", "abc")]),
            req("GET", "/", &[("upgrade", "websocket")]),
            req("GET", "/x", &[("upgrade", "h2c")]),
        ] {
            let res = app.clone().oneshot(probe).await.expect("response");
            assert_eq!(res.status(), StatusCode::NOT_FOUND);
        }

        // Health & readiness probes return 200 with security headers and x-request-id.
        let health = app
            .clone()
            .oneshot(req("GET", "/api/health", &[]))
            .await
            .expect("health");
        assert_eq!(health.status(), StatusCode::OK);
        assert!(health.headers().contains_key("x-request-id"));
        assert_eq!(
            health
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
        assert_eq!(
            health
                .headers()
                .get(header::X_FRAME_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("DENY")
        );

        let ready = app
            .clone()
            .oneshot(req("GET", "/api/ready", &[]))
            .await
            .expect("ready");
        assert_eq!(ready.status(), StatusCode::OK);

        // ConnectRPC (JSON codec) is served under /rpc behind the same middleware.
        let mut rpc = Request::builder()
            .method("POST")
            .uri("/rpc/rustnext.v1.GreetService/Greet")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"name":" Rust "}"#))
            .expect("request");
        rpc.extensions_mut().insert(ConnectInfo(SocketAddr::new(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            12345,
        )));
        let res = app.oneshot(rpc).await.expect("rpc");
        assert_eq!(res.status(), StatusCode::OK);
        assert!(res.headers().contains_key("x-request-id"));
        let body = axum::body::to_bytes(res.into_body(), 1024)
            .await
            .expect("body");
        assert_eq!(&body[..], br#"{"message":"Hello, Rust!"}"#);
    }

    #[cfg(debug_assertions)]
    async fn silent_frontend() -> (Arc<ProxyTarget>, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let url = format!("http://{}", listener.local_addr().expect("addr"));
        let target = Arc::new(ProxyTarget::parse(&url).expect("valid target"));
        let held = tokio::spawn(async move {
            let mut open = Vec::new();
            while let Ok((socket, _)) = listener.accept().await {
                open.push(socket);
            }
        });
        (target, held)
    }

    #[cfg(debug_assertions)]
    #[tokio::test]
    async fn a_stray_upgrade_does_not_hold_the_proxy_open() {
        let (target, held) = silent_frontend().await;
        let client: ProxyClient = Client::builder(TokioExecutor::new()).build_http();
        let mut upgrade = req(
            "GET",
            dev_proxy::DEV_HMR[0],
            &[("upgrade", "websocket"), ("connection", "upgrade")],
        );
        let on = hyper::upgrade::on(&mut upgrade);
        upgrade.extensions_mut().insert(on);
        let res = tokio::time::timeout(
            dev_proxy::UPGRADE_WAIT * 5,
            dev_proxy::proxy_hmr_upgrade(Arc::clone(&target), client.clone(), upgrade),
        )
        .await
        .expect("answered before the client gave up");
        assert_eq!(res.status(), StatusCode::GATEWAY_TIMEOUT);
        let page = proxy_page(target, client, req("GET", "/", &[]));
        assert!(
            tokio::time::timeout(dev_proxy::UPGRADE_WAIT * 2, page)
                .await
                .is_err(),
            "ordinary pages keep waiting for a slow frontend"
        );
        held.abort();
    }
}
