use axum::{
    Json,
    extract::{FromRequest, Request},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use rust_next_shared::Validate;
use serde::de::DeserializeOwned;

use super::ErrorResponse;

/// JSON extractor that enforces [`Validate`] before the handler runs.
pub struct ValidatedJson<T>(pub T);

impl<S, T> FromRequest<S> for ValidatedJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Validate,
{
    type Rejection = Response;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let Json(value) = Json::<T>::from_request(req, state).await.map_err(|err| {
            (
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse {
                    error: err.body_text(),
                }),
            )
                .into_response()
        })?;

        if let Err(error) = value.validate() {
            return Err((StatusCode::BAD_REQUEST, Json(ErrorResponse { error })).into_response());
        }

        Ok(Self(value))
    }
}
