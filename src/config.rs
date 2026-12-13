use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::time::Duration;

use anyhow::{Context, ensure};
use axum::http::HeaderValue;
use serde::Deserialize;

use crate::server::client_ip::TrustedProxies;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum AppMode {
    Full,
    ApiOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LogFormat {
    Pretty,
    Json,
}

/// A validated HTTP proxy target (scheme + authority + pre-built `Host` header).
/// Constructing this type guarantees the upstream URL is well-formed.
#[derive(Debug, Clone)]
pub struct ProxyTarget {
    scheme: hyper::http::uri::Scheme,
    authority: hyper::http::uri::Authority,
    host_header: HeaderValue,
    display: String,
}

impl ProxyTarget {
    pub fn parse(raw: &str) -> anyhow::Result<Self> {
        let uri: hyper::Uri = raw
            .parse()
            .with_context(|| format!("invalid SERVER_PROXY_URL '{raw}'"))?;
        let scheme = uri
            .scheme()
            .cloned()
            .unwrap_or(hyper::http::uri::Scheme::HTTP);
        ensure!(
            scheme == hyper::http::uri::Scheme::HTTP || scheme == hyper::http::uri::Scheme::HTTPS,
            "SERVER_PROXY_URL '{raw}' must use http or https scheme"
        );
        let authority = uri
            .authority()
            .cloned()
            .with_context(|| format!("SERVER_PROXY_URL '{raw}' must include host"))?;
        let host_header = HeaderValue::from_str(authority.as_str())
            .with_context(|| format!("invalid host header in SERVER_PROXY_URL '{raw}'"))?;
        let display = format!("{scheme}://{authority}");
        Ok(Self {
            scheme,
            authority,
            host_header,
            display,
        })
    }

    pub fn as_str(&self) -> &str {
        &self.display
    }

    pub fn host_header(&self) -> HeaderValue {
        self.host_header.clone()
    }

    pub fn build_uri(&self, path_query: &str) -> Result<hyper::Uri, axum::http::StatusCode> {
        // Only accept origin-form paths (`/foo?bar`), never scheme-relative (`//evil`)
        // or authority-form (`@evil`), making URI authority confusion impossible.
        if !path_query.starts_with('/') || path_query.starts_with("//") {
            return Err(axum::http::StatusCode::BAD_REQUEST);
        }

        hyper::Uri::builder()
            .scheme(self.scheme.clone())
            .authority(self.authority.clone())
            .path_and_query(path_query)
            .build()
            .map_err(|_| axum::http::StatusCode::BAD_REQUEST)
    }
}

/// Resolved runtime mode. `Full` always carries a validated `ProxyTarget`;
/// `ApiOnly` carries none, making mismatched mode/proxy state unrepresentable.
#[derive(Debug, Clone)]
pub enum RuntimeMode {
    Full { proxy_target: ProxyTarget },
    ApiOnly,
}

/// CORS policy enforced by construction:
/// it is structurally impossible to combine wildcard/mirrored origins with credentials.
#[derive(Debug, Clone)]
pub enum CorsPolicy {
    /// No `CorsLayer` attached — same-origin requests work natively.
    Disabled,
    /// `CORS_ORIGINS=*` — any origin allowed, credentials strictly disabled.
    PermissiveNoCredentials,
    /// Explicit origin allowlist with credentials enabled.
    AllowList(Vec<HeaderValue>),
    /// Debug-only convenience: any `http://localhost:<port>` or `http://127.0.0.1:<port>`.
    #[cfg(debug_assertions)]
    LocalDev,
}

impl CorsPolicy {
    fn from_env(raw: Option<&str>) -> anyhow::Result<Self> {
        let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            #[cfg(debug_assertions)]
            return Ok(Self::LocalDev);
            #[cfg(not(debug_assertions))]
            return Ok(Self::Disabled);
        };

        if raw == "*" {
            return Ok(Self::PermissiveNoCredentials);
        }

        let origins: Vec<HeaderValue> = raw
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|origin| {
                ensure!(
                    origin != "*",
                    "CORS_ORIGINS cannot mix '*' with explicit origins"
                );
                HeaderValue::from_str(origin)
                    .with_context(|| format!("invalid CORS_ORIGINS entry: '{origin}'"))
            })
            .collect::<anyhow::Result<_>>()?;

        if origins.is_empty() {
            return Ok(Self::Disabled);
        }

        Ok(Self::AllowList(origins))
    }
}

#[derive(Debug, Deserialize)]
struct RawConfig {
    app_mode: AppMode,
    host: String,
    server_port: u16,
    port: u16,
    server_proxy_url: Option<String>,
    database_url: Option<String>,
    cors_origins: Option<String>,
    trusted_proxies: Option<String>,
    log_format: LogFormat,
    swagger_ui: bool,
    rate_limit_per_second: NonZeroU64,
    rate_limit_burst: NonZeroU32,
    request_timeout_secs: NonZeroU64,
    max_body_bytes: NonZeroUsize,
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub mode: RuntimeMode,
    pub host: String,
    pub server_port: u16,
    pub database_url: Option<String>,
    pub cors: CorsPolicy,
    pub trusted_proxies: TrustedProxies,
    pub log_format: LogFormat,
    pub swagger_ui: bool,
    pub rate_limit_per_second: NonZeroU64,
    pub rate_limit_burst: NonZeroU32,
    pub request_timeout: Duration,
    pub max_body_bytes: NonZeroUsize,
}

impl AppConfig {
    pub fn load(cli: &CliOverrides) -> anyhow::Result<Self> {
        let default_log_format = if cfg!(debug_assertions) {
            "pretty"
        } else {
            "json"
        };

        let mut builder = config::Config::builder()
            .set_default("app_mode", "full")?
            .set_default("host", "127.0.0.1")?
            .set_default("server_port", 3000_i64)?
            .set_default("port", 3001_i64)?
            .set_default("log_format", default_log_format)?
            .set_default("swagger_ui", true)?
            .set_default("rate_limit_per_second", 2_i64)?
            .set_default("rate_limit_burst", 10_i64)?
            .set_default("request_timeout_secs", 30_i64)?
            .set_default("max_body_bytes", 1_048_576_i64)?
            .add_source(config::Environment::default());

        if let Some(ref host) = cli.host {
            builder = builder.set_override("host", host.as_str())?;
        }
        if let Some(port) = cli.port {
            builder = builder.set_override("server_port", port as i64)?;
        }
        if let Some(mode) = cli.mode {
            let mode_str = match mode {
                AppMode::Full => "full",
                AppMode::ApiOnly => "api-only",
            };
            builder = builder.set_override("app_mode", mode_str)?;
        }

        let raw: RawConfig = builder.build()?.try_deserialize()?;
        let mode = match raw.app_mode {
            AppMode::Full => {
                let url = raw
                    .server_proxy_url
                    .unwrap_or_else(|| format!("http://127.0.0.1:{}", raw.port));
                RuntimeMode::Full {
                    proxy_target: ProxyTarget::parse(&url)?,
                }
            }
            AppMode::ApiOnly => RuntimeMode::ApiOnly,
        };
        let cors = CorsPolicy::from_env(raw.cors_origins.as_deref())?;
        let trusted_proxies = TrustedProxies::from_env(raw.trusted_proxies.as_deref())?;

        Ok(Self {
            mode,
            host: raw.host,
            server_port: raw.server_port,
            database_url: raw.database_url,
            cors,
            trusted_proxies,
            log_format: raw.log_format,
            swagger_ui: raw.swagger_ui,
            rate_limit_per_second: raw.rate_limit_per_second,
            rate_limit_burst: raw.rate_limit_burst,
            request_timeout: Duration::from_secs(raw.request_timeout_secs.get()),
            max_body_bytes: raw.max_body_bytes,
        })
    }

    pub fn addr(&self) -> String {
        format!("{}:{}", self.host, self.server_port)
    }
}

#[derive(Debug, clap::Parser)]
#[command(name = "rust-next", about = "Rust + Next.js server")]
pub struct CliOverrides {
    #[arg(long, short = 'H', help = "Server host")]
    pub host: Option<String>,

    #[arg(long, short = 'p', help = "Server port")]
    pub port: Option<u16>,

    #[arg(long, short = 'm', value_enum, help = "App mode")]
    pub mode: Option<AppMode>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cors_policy_enforces_sound_variants() {
        assert!(matches!(
            CorsPolicy::from_env(Some("*")).expect("wildcard"),
            CorsPolicy::PermissiveNoCredentials
        ));
        assert!(CorsPolicy::from_env(Some("*,https://example.com")).is_err());
        match CorsPolicy::from_env(Some("https://a.com, https://b.com")).expect("list") {
            CorsPolicy::AllowList(origins) => assert_eq!(origins.len(), 2),
            other => panic!("expected AllowList, got {other:?}"),
        }
    }

    #[test]
    fn proxy_target_rejects_invalid_schemes_and_authority_confusion() {
        assert!(ProxyTarget::parse("ftp://127.0.0.1:3001").is_err());
        assert!(ProxyTarget::parse("/relative").is_err());

        let target = ProxyTarget::parse("http://127.0.0.1:3001").expect("valid target");
        assert_eq!(
            target.build_uri("/wasm?a=1").expect("valid").to_string(),
            "http://127.0.0.1:3001/wasm?a=1"
        );
        for bad in ["//evil.com/", "@evil.com/", "http://evil.com/"] {
            assert_eq!(
                target.build_uri(bad),
                Err(axum::http::StatusCode::BAD_REQUEST)
            );
        }
    }
}
