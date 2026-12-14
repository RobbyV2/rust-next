use std::future::Future;
use std::pin::Pin;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone)]
pub struct StoreError(pub String);

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StoreError {}

/// Storage-agnostic data store port.
///
/// Implement this for any backend (SQLx/Postgres, SQLite, libSQL, MongoDB, Redis,
/// SpacetimeDB, or a remote HTTP/gRPC service) and attach it via `AppState::with_store`.
pub trait DataStore: Send + Sync {
    fn name(&self) -> &'static str;

    fn health_check(&self) -> BoxFuture<'_, Result<(), StoreError>>;
}

/// Default stateless store used when no database is configured.
#[derive(Debug, Default)]
pub struct NoopStore;

impl DataStore for NoopStore {
    fn name(&self) -> &'static str {
        "none"
    }

    fn health_check(&self) -> BoxFuture<'_, Result<(), StoreError>> {
        Box::pin(async { Ok(()) })
    }
}
