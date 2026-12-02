use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::web::middleware::{current_response_info, is_production_context};
use crate::web::response::{ApiFieldError, ApiResponse, EmptyData};

#[derive(Clone, Debug)]
pub struct ErrorLogDetail {
    pub detail: String,
}

#[allow(dead_code)]
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("Validation failed")]
    Validation(Vec<ApiFieldError>),

    #[error("{0}")]
    BadRequest(String),

    #[error("{0}")]
    Unauthorized(String),

    #[error("{0}")]
    Forbidden(String),

    #[error("{0}")]
    NotFound(String),

    #[error("{0}")]
    RouteNotFound(String),

    #[error("{0}")]
    Conflict(String),

    #[error("{0}")]
    TooManyRequests(String),

    #[error("{0}")]
    BadGateway(String),

    #[error("{0}")]
    ServiceUnavailable(String),

    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

struct ErrorDetails {
    status: StatusCode,
    code: &'static str,
    message: String,
    errors: Option<Vec<ApiFieldError>>,
    log_detail: String,
}

fn simple_error_details(status: StatusCode, code: &'static str, msg: String) -> ErrorDetails {
    ErrorDetails {
        status,
        code,
        message: msg.clone(),
        errors: None,
        log_detail: msg,
    }
}

fn database_error_details(err: sqlx::Error) -> ErrorDetails {
    match err {
        sqlx::Error::RowNotFound => simple_error_details(
            StatusCode::NOT_FOUND,
            "RESOURCE_NOT_FOUND",
            String::from("Resource not found"),
        ),
        other => {
            let is_duplicate = other
                .as_database_error()
                .and_then(sqlx::error::DatabaseError::code)
                .is_some_and(|code| code == "1062");

            if is_duplicate {
                simple_error_details(
                    StatusCode::CONFLICT,
                    "RESOURCE_CONFLICT",
                    String::from("Resource already exists"),
                )
            } else {
                internal_error_details("Database operation failed", &other)
            }
        }
    }
}

fn internal_error_details(label: &str, err: &dyn std::fmt::Display) -> ErrorDetails {
    let raw_detail = err.to_string();
    tracing::error!(error = %raw_detail, "{label}");
    let message = if is_production_context() {
        String::from("Internal server error")
    } else {
        raw_detail.clone()
    };
    ErrorDetails {
        status: StatusCode::INTERNAL_SERVER_ERROR,
        code: "INTERNAL_ERROR",
        message,
        errors: None,
        log_detail: raw_detail,
    }
}

impl AppError {
    fn into_details(self) -> ErrorDetails {
        match self {
            Self::Validation(errors) => {
                let summary = errors
                    .iter()
                    .map(|item| format!("{}: {}", item.field, item.message))
                    .collect::<Vec<_>>()
                    .join("; ");
                ErrorDetails {
                    status: StatusCode::UNPROCESSABLE_ENTITY,
                    code: "VALIDATION_FAILED",
                    message: String::from("Validation failed"),
                    errors: Some(errors),
                    log_detail: summary,
                }
            }
            Self::BadRequest(msg) => {
                simple_error_details(StatusCode::BAD_REQUEST, "BAD_REQUEST", msg)
            }
            Self::Unauthorized(msg) => {
                simple_error_details(StatusCode::UNAUTHORIZED, "UNAUTHORIZED", msg)
            }
            Self::Forbidden(msg) => simple_error_details(StatusCode::FORBIDDEN, "FORBIDDEN", msg),
            Self::NotFound(msg) => {
                simple_error_details(StatusCode::NOT_FOUND, "RESOURCE_NOT_FOUND", msg)
            }
            Self::RouteNotFound(msg) => {
                simple_error_details(StatusCode::NOT_FOUND, "ROUTE_NOT_FOUND", msg)
            }
            Self::Conflict(msg) => {
                simple_error_details(StatusCode::CONFLICT, "RESOURCE_CONFLICT", msg)
            }
            Self::TooManyRequests(msg) => {
                simple_error_details(StatusCode::TOO_MANY_REQUESTS, "TOO_MANY_REQUESTS", msg)
            }
            Self::BadGateway(msg) => {
                simple_error_details(StatusCode::BAD_GATEWAY, "BAD_GATEWAY", msg)
            }
            Self::ServiceUnavailable(msg) => {
                simple_error_details(StatusCode::SERVICE_UNAVAILABLE, "SERVICE_UNAVAILABLE", msg)
            }
            Self::Database(err) => database_error_details(err),
            Self::Internal(err) => internal_error_details("Internal error", &err),
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let details = self.into_details();
        let envelope: ApiResponse<EmptyData> = ApiResponse {
            success: false,
            status_code: details.status.as_u16(),
            error_code: Some(String::from(details.code)),
            message: details.message,
            data: None,
            errors: details.errors,
            meta: None,
            info: current_response_info(),
        };

        let mut response = match sonic_rs::to_vec(&envelope) {
            Ok(bytes) => (
                details.status,
                [(header::CONTENT_TYPE, "application/json")],
                bytes,
            )
                .into_response(),
            Err(err) => {
                tracing::error!(error = %err, "Failed to serialize error response");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        };

        response.extensions_mut().insert(ErrorLogDetail {
            detail: details.log_detail,
        });
        response
    }
}
