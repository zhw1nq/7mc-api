use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use utoipa::ToSchema;

use crate::infra::cache_control_config::CacheControlPolicy;
use crate::web::middleware::current_response_info;

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ResponseInfo {
    pub request_id: String,
    pub route: String,
    pub timestamp: String,
    pub response_time: String,
    pub powered_by: &'static str,
    pub development: &'static str,
    pub build: &'static str,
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
pub struct EmptyData;

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApiResponse<T> {
    pub success: bool,
    pub status_code: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<ApiFieldError>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta: Option<PaginationMeta>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub info: Option<ResponseInfo>,
}

pub struct ApiJson<T> {
    pub status: StatusCode,
    pub message: String,
    pub data: Option<T>,
    pub meta: Option<PaginationMeta>,
    pub cache_control: Option<String>,
    pub etag: Option<String>,
}

impl ApiJson<EmptyData> {
    pub fn message(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::OK,
            message: message.into(),
            data: None,
            meta: None,
            cache_control: None,
            etag: None,
        }
    }

    pub fn no_content() -> Self {
        Self {
            status: StatusCode::NO_CONTENT,
            message: String::new(),
            data: None,
            meta: None,
            cache_control: None,
            etag: None,
        }
    }

    pub fn not_modified(etag: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_MODIFIED,
            message: String::new(),
            data: None,
            meta: None,
            cache_control: None,
            etag: Some(etag.into()),
        }
    }
}

impl<T> ApiJson<T> {
    pub fn ok(data: T) -> Self {
        Self {
            status: StatusCode::OK,
            message: String::from("Request successful"),
            data: Some(data),
            meta: None,
            cache_control: None,
            etag: None,
        }
    }

    pub fn with_status(status: StatusCode, data: T, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
            data: Some(data),
            meta: None,
            cache_control: None,
            etag: None,
        }
    }

    #[must_use]
    pub fn with_meta(mut self, meta: PaginationMeta) -> Self {
        self.meta = Some(meta);
        self
    }

    #[must_use]
    pub fn with_cache(mut self, policy: &CacheControlPolicy) -> Self {
        self.cache_control = Some(policy.header_value());
        self
    }

    #[must_use]
    pub fn with_etag(mut self, etag: impl Into<String>) -> Self {
        self.etag = Some(etag.into());
        self
    }

    pub fn not_modified_with_etag(etag: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_MODIFIED,
            message: String::new(),
            data: None,
            meta: None,
            cache_control: None,
            etag: Some(etag.into()),
        }
    }
}

pub struct ApiRawJson {
    pub status: StatusCode,
    pub message: String,
    pub raw_json: Vec<u8>,
    pub cache_control: Option<String>,
}

impl ApiRawJson {
    pub fn ok(raw_json: Vec<u8>) -> Self {
        Self {
            status: StatusCode::OK,
            message: String::from("Request successful"),
            raw_json,
            cache_control: None,
        }
    }

    #[must_use]
    pub fn with_cache(mut self, policy: &CacheControlPolicy) -> Self {
        self.cache_control = Some(policy.header_value());
        self
    }
}

impl<T> ApiJson<T>
where
    T: Serialize,
{
    fn build_response(self) -> Response {
        if self.status == StatusCode::NO_CONTENT {
            return StatusCode::NO_CONTENT.into_response();
        }
        if self.status == StatusCode::NOT_MODIFIED {
            let mut res = StatusCode::NOT_MODIFIED.into_response();
            attach_etag(&mut res, self.etag.as_deref());
            attach_cache_control(&mut res, self.cache_control.as_deref());
            return res;
        }

        let envelope = ApiResponse {
            success: self.status.is_success(),
            status_code: self.status.as_u16(),
            error_code: None,
            message: self.message,
            data: self.data,
            errors: None,
            meta: self.meta,
            info: current_response_info(),
        };

        match sonic_rs::to_vec(&envelope) {
            Ok(bytes) => {
                let mut res = (
                    self.status,
                    [(header::CONTENT_TYPE, "application/json")],
                    bytes,
                )
                    .into_response();
                attach_etag(&mut res, self.etag.as_deref());
                attach_cache_control(&mut res, self.cache_control.as_deref());
                res
            }
            Err(err) => {
                tracing::error!(error = %err, "Failed to serialize API response");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }
}

impl<T> IntoResponse for ApiJson<T>
where
    T: Serialize,
{
    fn into_response(self) -> Response {
        self.build_response()
    }
}

impl IntoResponse for ApiRawJson {
    fn into_response(self) -> Response {
        let trimmed = self.raw_json.trim_ascii();
        if trimmed.is_empty() {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }

        let envelope = ApiResponse::<EmptyData> {
            success: self.status.is_success(),
            status_code: self.status.as_u16(),
            error_code: None,
            message: self.message,
            data: None,
            errors: None,
            meta: None,
            info: current_response_info(),
        };

        let Ok(mut prefix) = sonic_rs::to_vec(&envelope) else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        if prefix.pop() != Some(b'}') {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }

        let mut bytes = Vec::with_capacity(prefix.len() + trimmed.len() + 10);
        bytes.extend_from_slice(&prefix);
        bytes.extend_from_slice(b",\"data\":");
        bytes.extend_from_slice(trimmed);
        bytes.push(b'}');

        let mut res = (
            self.status,
            [(header::CONTENT_TYPE, "application/json")],
            bytes,
        )
            .into_response();
        attach_cache_control(&mut res, self.cache_control.as_deref());
        res
    }
}

fn attach_cache_control(res: &mut Response, cache_control: Option<&str>) {
    if let Some(cc) = cache_control
        && let Ok(val) = header::HeaderValue::from_str(cc)
    {
        res.headers_mut().insert(header::CACHE_CONTROL, val);
    }
}

fn attach_etag(res: &mut Response, etag: Option<&str>) {
    if let Some(tag) = etag
        && let Ok(val) = header::HeaderValue::from_str(tag)
    {
        res.headers_mut().insert(header::ETAG, val);
    }
}
