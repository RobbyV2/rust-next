use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::time::Duration;

use anyhow::{Context, ensure};
use axum::http::HeaderValue;
use tracing_subscriber::filter::{LevelFilter, Targets};

use crate::client_ip::TrustedProxies;

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum AppMode {
    /// Serve `/api/*` and proxy every other GET/HEAD to Next.js.
    Full,
    /// Serve `/api/*` only (Next.js runs separately and rewrites `/api/*` here).
    ApiOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum LogFormat {
    Pretty,
    Json,
}

impl Default for LogFormat {
    fn default() -> Self {
        if cfg!(debug_assertions) {
            Self::Pretty
        } else {
            Self::Json
        }
    }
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

impl Default for CorsPolicy {
    /// Unset `CORS_ORIGINS`: any localhost origin in debug builds, same-origin only in release.
    fn default() -> Self {
        #[cfg(debug_assertions)]
        return Self::LocalDev;
        #[cfg(not(debug_assertions))]
        return Self::Disabled;
    }
}

impl CorsPolicy {
    /// Parses `CORS_ORIGINS`: `*` (any origin, no credentials) or a comma-separated allowlist.
    pub fn parse(raw: &str) -> anyhow::Result<Self> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Ok(Self::default());
        }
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

/// `RUST_LOG`-style target filter (`info`, `warn,rust_next_server=debug,tower_http=trace`).
/// Uses `tracing_subscriber::filter::Targets`, which needs no regex engine.
fn parse_log_filter(raw: &str) -> Result<Targets, tracing_subscriber::filter::ParseError> {
    if raw.trim().is_empty() {
        return Ok(Targets::new().with_default(LevelFilter::INFO));
    }
    raw.parse()
}

/// Every setting is both a CLI flag and an environment variable (`.env.local` and `.env` are
/// loaded first); `server --help` lists them with their defaults. Values are parsed into
/// validated types here, so an invalid setting fails at startup with a precise message.
#[derive(Debug, clap::Parser)]
#[command(
    name = "server",
    version,
    about = "rust-next API server and Next.js proxy"
)]
pub struct Cli {
    /// Runtime mode
    #[arg(short, long, env = "APP_MODE", value_enum, default_value_t = AppMode::Full)]
    pub mode: AppMode,

    /// Bind address of the public entry point
    #[arg(short = 'H', long, env = "HOST", default_value = "127.0.0.1")]
    pub host: String,

    /// Bind port of the public entry point
    #[arg(short, long, env = "SERVER_PORT", default_value_t = 3000)]
    pub port: u16,

    /// Next.js port; the default proxy target in full mode is http://127.0.0.1:<PORT>
    #[arg(long, env = "PORT", default_value_t = 3001)]
    pub frontend_port: u16,

    /// Frontend URL that non-/api requests are proxied to in full mode
    #[arg(long, env = "SERVER_PROXY_URL", value_parser = ProxyTarget::parse)]
    pub proxy_url: Option<ProxyTarget>,

    /// Connection string for your `DataStore` implementation
    #[arg(long, env = "DATABASE_URL", hide_env_values = true)]
    pub database_url: Option<String>,

    /// `*` (any origin, no credentials) or a comma-separated origin allowlist.
    /// Unset: any localhost origin in debug builds, same-origin only in release builds
    #[arg(long, env = "CORS_ORIGINS", value_parser = CorsPolicy::parse)]
    pub cors_origins: Option<CorsPolicy>,

    /// Comma-separated reverse-proxy IPs/CIDRs allowed to set forwarded client-IP headers
    #[arg(long, env = "TRUSTED_PROXIES", value_parser = TrustedProxies::parse)]
    pub trusted_proxies: Option<TrustedProxies>,

    /// Log format [default: pretty in debug builds, json in release builds]
    #[arg(long, env = "LOG_FORMAT", value_enum)]
    pub log_format: Option<LogFormat>,

    /// Log filter, e.g. `info` or `warn,rust_next_server=debug,tower_http=trace`
    #[arg(long = "log", env = "RUST_LOG", default_value = "info", value_parser = parse_log_filter)]
    pub log_filter: Targets,

    /// Serve Swagger UI at /api/swagger-ui
    #[arg(
        long,
        env = "SWAGGER_UI",
        default_value_t = true,
        action = clap::ArgAction::Set,
        value_parser = clap::builder::BoolishValueParser::new(),
    )]
    pub swagger_ui: bool,

    /// /api/* token replenish rate per client IP
    #[arg(long, env = "RATE_LIMIT_PER_SECOND", default_value = "2")]
    pub rate_limit_per_second: NonZeroU64,

    /// /api/* burst size per client IP
    #[arg(long, env = "RATE_LIMIT_BURST", default_value = "10")]
    pub rate_limit_burst: NonZeroU32,

    /// /api/* request timeout in seconds
    #[arg(long, env = "REQUEST_TIMEOUT_SECS", default_value = "30")]
    pub request_timeout_secs: NonZeroU64,

    /// /api/* maximum request body size in bytes
    #[arg(long, env = "MAX_BODY_BYTES", default_value = "1048576")]
    pub max_body_bytes: NonZeroUsize,

    /// PEM certificate chain. With --tls-key, the listener serves HTTPS (HTTP/1.1 + HTTP/2)
    #[cfg(feature = "tls")]
    #[arg(long, env = "TLS_CERT", requires = "tls_key")]
    pub tls_cert: Option<std::path::PathBuf>,

    /// PEM private key for --tls-cert
    #[cfg(feature = "tls")]
    #[arg(long, env = "TLS_KEY", requires = "tls_cert")]
    pub tls_key: Option<std::path::PathBuf>,

    /// Also serve HTTP/3 over QUIC on the same port (UDP) when TLS is configured
    #[cfg(feature = "http3")]
    #[arg(
        long,
        env = "HTTP3",
        default_value_t = true,
        action = clap::ArgAction::Set,
        value_parser = clap::builder::BoolishValueParser::new(),
    )]
    pub http3: bool,
}

/// TLS settings for the opt-in `tls` / `http3` features.
#[cfg(feature = "tls")]
#[derive(Debug, Clone)]
pub struct TlsConfig {
    pub cert: std::path::PathBuf,
    pub key: std::path::PathBuf,
    /// Serve HTTP/3 alongside HTTPS (always `false` without the `http3` feature).
    pub http3: bool,
}

/// Fully resolved, validated runtime configuration.
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub mode: RuntimeMode,
    pub host: String,
    pub server_port: u16,
    pub database_url: Option<String>,
    pub cors: CorsPolicy,
    pub trusted_proxies: TrustedProxies,
    pub log_format: LogFormat,
    pub log_filter: Targets,
    pub swagger_ui: bool,
    pub rate_limit_per_second: NonZeroU64,
    pub rate_limit_burst: NonZeroU32,
    pub request_timeout: Duration,
    pub max_body_bytes: NonZeroUsize,
    /// `Some` when TLS_CERT and TLS_KEY are set: serve HTTPS (and HTTP/3) instead of plain HTTP.
    #[cfg(feature = "tls")]
    pub tls: Option<TlsConfig>,
}

impl Cli {
    pub fn into_config(self) -> anyhow::Result<AppConfig> {
        let mode = match self.mode {
            AppMode::Full => RuntimeMode::Full {
                proxy_target: match self.proxy_url {
                    Some(target) => target,
                    None => {
                        ProxyTarget::parse(&format!("http://127.0.0.1:{}", self.frontend_port))?
                    }
                },
            },
            AppMode::ApiOnly => RuntimeMode::ApiOnly,
        };

        Ok(AppConfig {
            mode,
            host: self.host,
            server_port: self.port,
            database_url: self.database_url,
            cors: self.cors_origins.unwrap_or_default(),
            trusted_proxies: self.trusted_proxies.unwrap_or_default(),
            log_format: self.log_format.unwrap_or_default(),
            log_filter: self.log_filter,
            swagger_ui: self.swagger_ui,
            rate_limit_per_second: self.rate_limit_per_second,
            rate_limit_burst: self.rate_limit_burst,
            request_timeout: Duration::from_secs(self.request_timeout_secs.get()),
            max_body_bytes: self.max_body_bytes,
            #[cfg(feature = "tls")]
            tls: self
                .tls_cert
                .zip(self.tls_key)
                .map(|(cert, key)| TlsConfig {
                    cert,
                    key,
                    #[cfg(feature = "http3")]
                    http3: self.http3,
                    #[cfg(not(feature = "http3"))]
                    http3: false,
                }),
        })
    }
}

impl AppConfig {
    pub fn addr(&self) -> String {
        format!("{}:{}", self.host, self.server_port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cors_policy_enforces_sound_variants() {
        assert!(matches!(
            CorsPolicy::parse("*").expect("wildcard"),
            CorsPolicy::PermissiveNoCredentials
        ));
        assert!(CorsPolicy::parse("*,https://example.com").is_err());
        match CorsPolicy::parse("https://a.com, https://b.com").expect("list") {
            CorsPolicy::AllowList(origins) => assert_eq!(origins.len(), 2),
            other => panic!("expected AllowList, got {other:?}"),
        }
    }

    #[test]
    fn cli_definition_is_valid() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }

    #[test]
    fn cli_parses_into_validated_config() {
        use clap::Parser;
        let config = Cli::try_parse_from([
            "server",
            "--mode",
            "api-only",
            "--cors-origins",
            "*",
            "--trusted-proxies",
            "10.0.0.0/8",
            "--log",
            "warn,rust_next_server=debug",
            "--swagger-ui",
            "no",
            "--rate-limit-per-second",
            "5",
        ])
        .expect("valid flags")
        .into_config()
        .expect("valid config");
        assert!(matches!(config.mode, RuntimeMode::ApiOnly));
        assert!(matches!(config.cors, CorsPolicy::PermissiveNoCredentials));
        assert!(matches!(
            config.trusted_proxies,
            TrustedProxies::AllowList(_)
        ));
        assert!(!config.swagger_ui);
        assert_eq!(config.rate_limit_per_second.get(), 5);

        for bad in [
            &["server", "--rate-limit-per-second", "0"][..],
            &["server", "--cors-origins", "*,https://a.com"],
            &["server", "--proxy-url", "ftp://x"],
            &["server", "--log", "not a filter=="],
        ] {
            assert!(
                Cli::try_parse_from(bad).is_err(),
                "{bad:?} must be rejected"
            );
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
