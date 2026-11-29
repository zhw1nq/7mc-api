use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use utoipa::ToSchema;

use crate::core::middleware::current_response_info;

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ResponseInfo {
    pub api_version: String,
    pub service: String,
    pub environment: String,
    pub route: String,
    pub request_id: String,
    pub timestamp: String,
    pub response_time: String,
    pub powered_by: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PaginationMeta {
    pub page: u64,
    pub limit: u64,
    pub total: u64,
    pub total_pages: u64,
    pub has_next_page: bool,
    pub has_prev_page: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApiFieldError {
    pub field: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApiResponse<T> {
    pub success: bool,
    pub status_code: u16,
    pub message: String,
    pub data: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<ApiFieldError>>,
    pub meta: Option<PaginationMeta>,
    pub info: Option<ResponseInfo>,
}

pub struct ApiJson<T> {
    pub status: StatusCode,
    pub message: String,
    pub data: Option<T>,
    pub meta: Option<PaginationMeta>,
}

impl<T> ApiJson<T> {
    pub fn ok(data: T) -> Self {
        Self {
            status: StatusCode::OK,
            message: String::from("Request successful"),
            data: Some(data),
            meta: None,
        }
    }

    pub fn with_status(status: StatusCode, data: T, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
            data: Some(data),
            meta: None,
        }
    }
}

impl<T> IntoResponse for ApiJson<T>
where
    T: Serialize,
{
    fn into_response(self) -> Response {
        let envelope = ApiResponse {
            success: self.status.is_success(),
            status_code: self.status.as_u16(),
            message: self.message,
            data: self.data,
            errors: None,
            meta: self.meta,
            info: current_response_info(),
        };

        match sonic_rs::to_vec(&envelope) {
            Ok(bytes) => (
                self.status,
                [(header::CONTENT_TYPE, "application/json")],
                bytes,
            )
                .into_response(),
            Err(err) => {
                tracing::error!(error = %err, "Failed to serialize API response");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }
}
