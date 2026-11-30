use axum::body::Body;
use axum::http::header::{CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE};
use axum::response::Response;

use crate::infra::cache_control_config::CacheControlPolicy;
use crate::web::error::AppError;

pub async fn proxy_image(
    http: &reqwest::Client,
    url: &str,
    cache_policy: &CacheControlPolicy,
) -> Result<Response, AppError> {
    let upstream_res =
        http.get(url).send().await.map_err(|_| {
            AppError::BadGateway(String::from("Failed to fetch image from upstream"))
        })?;

    if !upstream_res.status().is_success() {
        return Err(AppError::BadGateway(format!(
            "Upstream image host returned status {}",
            upstream_res.status()
        )));
    }

    let cache_header = cache_policy.header_value();
    let mut response_builder = Response::builder().header(CACHE_CONTROL, cache_header);

    if let Some(content_type) = upstream_res.headers().get(CONTENT_TYPE) {
        response_builder = response_builder.header(CONTENT_TYPE, content_type);
    }

    if let Some(content_length) = upstream_res.headers().get(CONTENT_LENGTH) {
        response_builder = response_builder.header(CONTENT_LENGTH, content_length);
    }

    let bytes = upstream_res
        .bytes()
        .await
        .map_err(|_| AppError::BadGateway(String::from("Failed to read upstream image data")))?;

    response_builder
        .body(Body::from(bytes))
        .map_err(|err| AppError::Internal(anyhow::anyhow!(err)))
}
