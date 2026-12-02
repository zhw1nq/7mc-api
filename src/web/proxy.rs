use std::time::Duration;

use axum::body::Body;
use axum::http::header::{CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE};
use axum::response::Response;

use crate::infra::cache_control_config::CacheControlPolicy;
use crate::web::error::AppError;

const MAX_PROXY_IMAGE_BYTES: usize = 10 * 1024 * 1024;
const PROXY_IMAGE_TIMEOUT_SECS: u64 = 10;

const ALLOWED_MEDIA_HOST_SUFFIXES: &[&str] = &[
    "steamstatic.com",
    "akamaihd.net",
    "discordapp.com",
    "discordapp.net",
    "faceit-cdn.net",
];

pub async fn proxy_image(
    http: &reqwest::Client,
    url: &str,
    cache_policy: &CacheControlPolicy,
) -> Result<Response, AppError> {
    if !is_allowed_media_url(url) {
        return Err(AppError::BadGateway(String::from(
            "Unsupported upstream image host or scheme",
        )));
    }

    let mut upstream_res = http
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
    let Some(ref ct) = content_type_header else {
        return Err(AppError::BadGateway(String::from(
            "Upstream image missing content type",
        )));
    };
    let ct_essence = ct
        .to_str()
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if (!ct_essence.starts_with("image/") && !ct_essence.starts_with("video/"))
        || ct_essence.starts_with("image/svg")
    {
        return Err(AppError::BadGateway(String::from(
            "Upstream returned unsupported media content type",
        )));
    }

    let initial_cap = upstream_res
        .content_length()
        .and_then(|len| usize::try_from(len).ok())
        .map_or(0, |len| len.min(MAX_PROXY_IMAGE_BYTES));
    let mut body_bytes = Vec::with_capacity(initial_cap);

    while let Some(chunk) = upstream_res
        .chunk()
        .await
        .map_err(|_| AppError::BadGateway(String::from("Failed to read upstream image data")))?
    {
        if body_bytes.len().saturating_add(chunk.len()) > MAX_PROXY_IMAGE_BYTES {
            return Err(AppError::BadGateway(String::from(
                "Upstream image exceeds size limit",
            )));
        }
        body_bytes.extend_from_slice(&chunk);
    }

    let cache_header = cache_policy.header_value();
    let mut response_builder = Response::builder().header(CACHE_CONTROL, cache_header);

    if let Some(content_type) = content_type_header {
        response_builder = response_builder.header(CONTENT_TYPE, content_type);
    }

    response_builder = response_builder.header(CONTENT_LENGTH, body_bytes.len().to_string());

    response_builder
        .body(Body::from(body_bytes))
        .map_err(|err| AppError::Internal(anyhow::anyhow!(err)))
}

fn is_allowed_media_url(url: &str) -> bool {
    let Some(after_scheme) = url.strip_prefix("https://") else {
        return false;
    };
    let authority_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    if authority.is_empty() || authority.contains('@') || authority.contains(':') {
        return false;
    }

    let host = authority.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || host.parse::<std::net::IpAddr>().is_ok() {
        return false;
    }

    ALLOWED_MEDIA_HOST_SUFFIXES.iter().any(|allowed| {
        host == *allowed
            || (host.len() > allowed.len()
                && host.ends_with(allowed)
                && host.as_bytes()[host.len() - allowed.len() - 1] == b'.')
    })
}

#[cfg(test)]
mod tests {
    use super::is_allowed_media_url;

    #[test]
    fn validates_allowed_media_hosts_only() {
        assert!(is_allowed_media_url(
            "https://avatars.steamstatic.com/abc_full.jpg"
        ));
        assert!(is_allowed_media_url(
            "https://cdn.discordapp.com/avatars/123/abc.png"
        ));
        assert!(is_allowed_media_url(
            "https://assets.faceit-cdn.net/users/123.jpeg"
        ));
        assert!(!is_allowed_media_url(
            "http://avatars.steamstatic.com/abc.jpg"
        ));
        assert!(!is_allowed_media_url(
            "https://evil-steamstatic.com/abc.jpg"
        ));
        assert!(!is_allowed_media_url(
            "https://avatars.steamstatic.com@evil.com/abc.jpg"
        ));
        assert!(!is_allowed_media_url("https://127.0.0.1/abc.jpg"));
        assert!(!is_allowed_media_url(
            "https://avatars.steamstatic.com:8443/abc.jpg"
        ));
    }
}
