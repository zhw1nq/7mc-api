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
    NotFound(String),

    #[error("{0}")]
    RouteNotFound(String),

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
            Self::BadRequest(msg) => ErrorDetails {
                status: StatusCode::BAD_REQUEST,
                code: "BAD_REQUEST",
                message: msg.clone(),
                errors: None,
                log_detail: msg,
            },
            Self::NotFound(msg) => ErrorDetails {
                status: StatusCode::NOT_FOUND,
                code: "RESOURCE_NOT_FOUND",
                message: msg.clone(),
                errors: None,
                log_detail: msg,
            },
            Self::RouteNotFound(msg) => ErrorDetails {
                status: StatusCode::NOT_FOUND,
                code: "ROUTE_NOT_FOUND",
                message: msg.clone(),
                errors: None,
                log_detail: msg,
            },
            Self::Database(err) => match err {
                sqlx::Error::RowNotFound => {
                    let msg = String::from("Resource not found");
                    ErrorDetails {
                        status: StatusCode::NOT_FOUND,
                        code: "RESOURCE_NOT_FOUND",
                        message: msg.clone(),
                        errors: None,
                        log_detail: msg,
                    }
                }
                other => {
                    let is_duplicate = other
                        .as_database_error()
                        .and_then(sqlx::error::DatabaseError::code)
                        .is_some_and(|code| code == "1062");

                    if is_duplicate {
                        let msg = String::from("Resource already exists");
                        ErrorDetails {
                            status: StatusCode::CONFLICT,
                            code: "RESOURCE_CONFLICT",
                            message: msg.clone(),
                            errors: None,
                            log_detail: msg,
                        }
                    } else {
                        let raw_detail = other.to_string();
                        tracing::error!(error = %raw_detail, "Database operation failed");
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
                }
            },
            Self::Internal(err) => {
                let raw_detail = err.to_string();
                tracing::error!(error = %raw_detail, "Internal error");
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
