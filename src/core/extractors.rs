use axum::body::Bytes;
use axum::extract::{FromRequest, FromRequestParts, Path, Query, Request};
use axum::http::request::Parts;
use garde::Validate;
use serde::de::DeserializeOwned;

use crate::core::error::AppError;
use crate::core::response::ApiFieldError;

#[allow(dead_code)]
pub struct AppJson<T>(pub T);

impl<S, T> FromRequest<S> for AppJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = AppError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let bytes = Bytes::from_request(req, state)
            .await
            .map_err(|err| AppError::BadRequest(err.body_text()))?;

        let value = sonic_rs::from_slice(&bytes)
            .map_err(|err| AppError::BadRequest(format!("Invalid JSON payload: {err}")))?;

        Ok(Self(value))
    }
}

#[allow(dead_code)]
pub struct AppQuery<T>(pub T);

impl<S, T> FromRequestParts<S> for AppQuery<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        Query::<T>::from_request_parts(parts, state)
            .await
            .map(|Query(val)| Self(val))
            .map_err(|err| AppError::BadRequest(err.body_text()))
    }
}

#[allow(dead_code)]
pub struct AppPath<T>(pub T);

impl<S, T> FromRequestParts<S> for AppPath<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Send,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        Path::<T>::from_request_parts(parts, state)
            .await
            .map(|Path(val)| Self(val))
            .map_err(|err| AppError::BadRequest(err.body_text()))
    }
}

#[allow(dead_code)]
pub struct AppValid<T>(pub T);

impl<S, T> FromRequest<S> for AppValid<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Validate<Context = ()>,
{
    type Rejection = AppError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let AppJson(value) = AppJson::<T>::from_request(req, state).await?;
        value.validate().map_err(|report| {
            let errors = report
                .iter()
                .map(|(path, err)| ApiFieldError {
                    field: path.to_string(),
                    message: err.message().to_owned(),
                    code: None,
                })
                .collect();
            AppError::Validation(errors)
        })?;
        Ok(Self(value))
    }
}
