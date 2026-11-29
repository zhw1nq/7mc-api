use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::core::middleware::{current_response_info, is_production_context};
use crate::core::response::{ApiFieldError, ApiResponse};

#[allow(dead_code)]
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("Validation failed")]
    Validation(Vec<ApiFieldError>),

    #[error("{0}")]
    BadRequest(String),

    #[error("{0}")]
    NotFound(String),

    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl AppError {
    fn status_and_details(self) -> (StatusCode, String, Option<Vec<ApiFieldError>>) {
        match self {
            Self::Validation(errors) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                String::from("Validation failed"),
                Some(errors),
            ),
            Self::BadRequest(msg) => (StatusCode::BAD_REQUEST, msg, None),
            Self::NotFound(msg) => (StatusCode::NOT_FOUND, msg, None),
            Self::Database(err) => match err {
                sqlx::Error::RowNotFound => (
                    StatusCode::NOT_FOUND,
                    String::from("Resource not found"),
                    None,
                ),
                other => {
                    let is_duplicate = other
                        .as_database_error()
                        .and_then(sqlx::error::DatabaseError::code)
                        .is_some_and(|code| code == "1062");

                    if is_duplicate {
                        (
                            StatusCode::CONFLICT,
                            String::from("Resource already exists"),
                            None,
                        )
                    } else {
                        tracing::error!(error = %other, "Database operation failed");
                        let message = if is_production_context() {
                            String::from("Internal server error")
                        } else {
                            other.to_string()
                        };
                        (StatusCode::INTERNAL_SERVER_ERROR, message, None)
                    }
                }
            },
            Self::Internal(err) => {
                tracing::error!(error = %err, "Internal error");
                let message = if is_production_context() {
                    String::from("Internal server error")
                } else {
                    err.to_string()
                };
                (StatusCode::INTERNAL_SERVER_ERROR, message, None)
            }
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, message, errors) = self.status_and_details();
        let envelope: ApiResponse<()> = ApiResponse {
            success: false,
            status_code: status.as_u16(),
            message,
            data: None,
            errors,
            meta: None,
            info: current_response_info(),
        };

        match sonic_rs::to_vec(&envelope) {
            Ok(bytes) => {
                (status, [(header::CONTENT_TYPE, "application/json")], bytes).into_response()
            }
            Err(err) => {
                tracing::error!(error = %err, "Failed to serialize error response");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }
}
