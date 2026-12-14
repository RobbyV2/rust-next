//! Server plumbing around [`rust_next_api`]: configuration, middleware, rate limiting,
//! client-IP resolution, the Next.js proxy (or embedded static frontend), and the opt-in
//! HTTPS (`tls`) and HTTP/3 (`http3`) listeners.

pub mod client_ip;
pub mod config;
#[cfg(feature = "embed-frontend")]
mod embedded;
#[cfg(feature = "http3")]
pub mod http3;
pub mod rate_limit;
pub mod route_builder;
#[cfg(feature = "tls")]
pub mod tls;

pub use route_builder::build_router;
