use std::time::Instant;

use axum::extract::{Request, State};
use axum::http::HeaderValue;
use axum::http::header::{HeaderName, X_CONTENT_TYPE_OPTIONS};
use axum::middleware::Next;
use axum::response::Response;
use chrono::{SecondsFormat, Utc};
use uuid::Uuid;

use crate::infra::config::AppConfig;
use crate::web::error::ErrorLogDetail;
use crate::web::response::ResponseInfo;

#[derive(Clone, Copy, Debug)]
pub struct RequestMetaConfig {
    pub is_production: bool,
    pub powered_by: &'static str,
    pub development: &'static str,
    pub build: &'static str,
}

impl From<&AppConfig> for RequestMetaConfig {
    fn from(config: &AppConfig) -> Self {
        Self {
            is_production: config.is_production(),
            powered_by: config.powered_by,
            development: config.development,
            build: config.build,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RequestContext {
    pub request_id: String,
    pub route: String,
    pub started_at: Instant,
    pub meta: RequestMetaConfig,
}

tokio::task_local! {
    pub static REQUEST_CONTEXT: RequestContext;
}

pub async fn request_context_middleware(
    State(meta): State<RequestMetaConfig>,
    req: Request,
    next: Next,
) -> Response {
    let header_name = HeaderName::from_static("x-request-id");
    let request_id = req
        .headers()
        .get(&header_name)
        .and_then(|val| val.to_str().ok())
        .map(str::trim)
        .filter(|val| is_valid_request_id(val))
        .map_or_else(|| Uuid::now_v7().to_string(), ToOwned::to_owned);

    let header_value = HeaderValue::from_str(&request_id).ok();
    let method = req.method().clone();
    let path = req.uri().path().to_owned();
    let query = req.uri().query().map(ToOwned::to_owned);
    let route = format!("{method} {path}");
    let started_at = Instant::now();

    let ctx = RequestContext {
        request_id,
        route,
        started_at,
        meta,
    };

    let mut response = REQUEST_CONTEXT.scope(ctx, next.run(req)).await;

    if let Some(val) = header_value {
        let req_id_text = val.to_str().unwrap_or("");
        log_http_response(
            &method,
            &path,
            query.as_deref(),
            &response,
            req_id_text,
            started_at,
        );
        response.headers_mut().insert(header_name, val);
    } else {
        log_http_response(&method, &path, query.as_deref(), &response, "", started_at);
    }

    response
        .headers_mut()
        .entry(X_CONTENT_TYPE_OPTIONS)
        .or_insert_with(|| HeaderValue::from_static("nosniff"));

    response
}

fn log_http_response(
    method: &axum::http::Method,
    path: &str,
    query: Option<&str>,
    response: &Response,
    request_id: &str,
    started_at: Instant,
) {
    let status = response.status().as_u16();
    if status < 400 {
        let is_asset = is_docs_asset(path);
        let enabled = if is_asset {
            tracing::enabled!(target: "http", tracing::Level::DEBUG)
        } else {
            tracing::enabled!(target: "http", tracing::Level::INFO)
        };
        if !enabled {
            return;
        }
    }

    let latency = format_elapsed(started_at);
    let short_id = request_id.split('-').next().unwrap_or(request_id);
    let full_path = match query {
        Some(q) => format!("{path}?{q}"),
        None => path.to_owned(),
    };
    let error_detail = response
        .extensions()
        .get::<ErrorLogDetail>()
        .map(|entry| entry.detail.as_str());

    if status >= 500 {
        if let Some(detail) = error_detail {
            tracing::error!(target: "http", %latency, id = %short_id, error = %detail, "{method} {full_path} -> {status}");
        } else {
            tracing::error!(target: "http", %latency, id = %short_id, "{method} {full_path} -> {status}");
        }
    } else if status >= 400 {
        if let Some(detail) = error_detail {
            tracing::warn!(target: "http", %latency, id = %short_id, error = %detail, "{method} {full_path} -> {status}");
        } else {
            tracing::warn!(target: "http", %latency, id = %short_id, "{method} {full_path} -> {status}");
        }
    } else if is_docs_asset(path) {
        tracing::debug!(target: "http", %latency, id = %short_id, "{method} {full_path} -> {status}");
    } else {
        tracing::info!(target: "http", %latency, id = %short_id, "{method} {full_path} -> {status}");
    }
}

fn is_docs_asset(path: &str) -> bool {
    path.starts_with("/docs/") || path.starts_with("/scalar/")
}

fn format_elapsed(started_at: Instant) -> String {
    let elapsed_us = started_at.elapsed().as_micros();
    if elapsed_us < 1_000 {
        format!("0.{:02}ms", elapsed_us / 10)
    } else {
        format!("{}ms", elapsed_us / 1_000)
    }
}

pub fn current_response_info() -> Option<ResponseInfo> {
    REQUEST_CONTEXT
        .try_with(|ctx| ResponseInfo {
            request_id: ctx.request_id.clone(),
            route: ctx.route.clone(),
            timestamp: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
            response_time: format_elapsed(ctx.started_at),
            powered_by: ctx.meta.powered_by,
            development: ctx.meta.development,
            build: ctx.meta.build,
        })
        .ok()
}

pub fn is_production_context() -> bool {
    REQUEST_CONTEXT
        .try_with(|ctx| ctx.meta.is_production)
        .unwrap_or(false)
}

fn is_valid_request_id(val: &str) -> bool {
    !val.is_empty()
        && val.len() <= 64
        && val
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}
