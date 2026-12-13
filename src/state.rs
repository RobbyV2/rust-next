use std::sync::Arc;

use crate::ports::{
    auth::{AuthProvider, UnconfiguredAuth},
    store::{DataStore, NoopStore},
};

/// Shared application state injected into Axum handlers.
///
/// Swap in any [`DataStore`] or [`AuthProvider`] via [`AppState::with_store`] and
/// [`AppState::with_auth`] without changing router wiring.
#[derive(Clone)]
pub struct AppState {
    pub store: Arc<dyn DataStore>,
    pub auth: Arc<dyn AuthProvider>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            store: Arc::new(NoopStore),
            auth: Arc::new(UnconfiguredAuth),
        }
    }
}

impl AppState {
    pub fn with_store<S: DataStore + 'static>(mut self, store: S) -> Self {
        self.store = Arc::new(store);
        self
    }

    pub fn with_auth<A: AuthProvider + 'static>(mut self, auth: A) -> Self {
        self.auth = Arc::new(auth);
        self
    }
}
