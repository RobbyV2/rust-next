use std::future::Future;
use std::pin::Pin;

use axum::{
    Json,
    extract::FromRequestParts,
    http::{HeaderMap, StatusCode, request::Parts},
    response::{IntoResponse, Response},
};

use crate::api::ErrorResponse;
use crate::state::AppState;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Authenticated caller identity returned by an [`AuthProvider`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    pub subject: String,
    pub roles: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum AuthError {
    Missing,
    Invalid(String),
    Unconfigured,
}

impl IntoResponse for AuthError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Self::Missing => (StatusCode::UNAUTHORIZED, "Authentication required".into()),
            Self::Invalid(msg) => (StatusCode::UNAUTHORIZED, msg),
            Self::Unconfigured => (
                StatusCode::NOT_IMPLEMENTED,
                "No AuthProvider configured on AppState".into(),
            ),
        };
        (status, Json(ErrorResponse { error: message })).into_response()
    }
}

/// Vendor-agnostic authentication port.
///
/// Implement this for JWT/JWKS, session cookies, OAuth2, Clerk, Supabase, SpacetimeDB
/// tokens, etc., and attach it via `AppState::with_auth`.
pub trait AuthProvider: Send + Sync {
    fn authenticate<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> BoxFuture<'a, Result<Option<Principal>, AuthError>>;
}

/// Default fail-closed provider: any route requiring [`AuthUser`] returns `501`
/// until a real [`AuthProvider`] is wired in.
#[derive(Debug, Default)]
pub struct UnconfiguredAuth;

impl AuthProvider for UnconfiguredAuth {
    fn authenticate<'a>(
        &'a self,
        _headers: &'a HeaderMap,
    ) -> BoxFuture<'a, Result<Option<Principal>, AuthError>> {
        Box::pin(async { Err(AuthError::Unconfigured) })
    }
}

/// Axum extractor that requires an authenticated [`Principal`].
/// Add `AuthUser(principal): AuthUser` to any handler to protect it.
#[derive(Debug, Clone)]
pub struct AuthUser(pub Principal);

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AuthError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        match state.auth.authenticate(&parts.headers).await? {
            Some(principal) => Ok(Self(principal)),
            None => Err(AuthError::Missing),
        }
    }
}

/// Axum extractor for routes that optionally accept an authenticated [`Principal`].
#[derive(Debug, Clone)]
pub struct OptionalAuthUser(pub Option<Principal>);

impl FromRequestParts<AppState> for OptionalAuthUser {
    type Rejection = AuthError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        match state.auth.authenticate(&parts.headers).await {
            Ok(principal) => Ok(Self(principal)),
            Err(AuthError::Missing | AuthError::Unconfigured) => Ok(Self(None)),
            Err(err) => Err(err),
        }
    }
}
