pub mod client_ip;
#[cfg(feature = "embed-frontend")]
mod embedded;
pub mod route_builder;

pub use route_builder::build_router;
