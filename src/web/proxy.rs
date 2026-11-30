use std::time::Duration;

use axum::body::Body;
use axum::http::header::{CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE};
use axum::response::Response;

use crate::infra::cache_control_config::CacheControlPolicy;
use crate::web::error::AppError;

const MAX_PROXY_IMAGE_BYTES: usize = 10 * 1024 * 1024;
const PROXY_IMAGE_TIMEOUT_SECS: u64 = 10;

pub async fn proxy_image(
    http: &reqwest::Client,
    url: &str,
    cache_policy: &CacheControlPolicy,
) -> Result<Response, AppError> {
    if !url.starts_with("https://") {
        return Err(AppError::BadGateway(String::from(
            "Unsupported upstream image scheme",
        )));
    }

    let upstream_res = http
        .get(url)
        .timeout(Duration::from_secs(PROXY_IMAGE_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|_| AppError::BadGateway(String::from("Failed to fetch image from upstream")))?;

    if !upstream_res.status().is_success() {
        return Err(AppError::BadGateway(format!(
            "Upstream image host returned status {}",
            upstream_res.status()
        )));
    }

    if let Some(len) = upstream_res.content_length()
        && len > u64::try_from(MAX_PROXY_IMAGE_BYTES).unwrap_or(u64::MAX)
    {
        return Err(AppError::BadGateway(String::from(
            "Upstream image exceeds size limit",
        )));
    }

    let content_type_header = upstream_res.headers().get(CONTENT_TYPE).cloned();
    if let Some(ref ct) = content_type_header {
        let ct_str = ct.to_str().unwrap_or("").trim().to_ascii_lowercase();
        if !ct_str.starts_with("image/") && !ct_str.starts_with("video/") {
            return Err(AppError::BadGateway(String::from(
                "Upstream returned unsupported media content type",
            )));
        }
    }

    let content_length_header = upstream_res.headers().get(CONTENT_LENGTH).cloned();
    let bytes = upstream_res
        .bytes()
        .await
        .map_err(|_| AppError::BadGateway(String::from("Failed to read upstream image data")))?;

    if bytes.len() > MAX_PROXY_IMAGE_BYTES {
        return Err(AppError::BadGateway(String::from(
            "Upstream image exceeds size limit",
        )));
    }

    let cache_header = cache_policy.header_value();
    let mut response_builder = Response::builder().header(CACHE_CONTROL, cache_header);

    if let Some(content_type) = content_type_header {
        response_builder = response_builder.header(CONTENT_TYPE, content_type);
    }

    if let Some(content_length) = content_length_header {
        response_builder = response_builder.header(CONTENT_LENGTH, content_length);
    }

    response_builder
        .body(Body::from(bytes))
        .map_err(|err| AppError::Internal(anyhow::anyhow!(err)))
}
