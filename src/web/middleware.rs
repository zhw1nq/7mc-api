use std::time::Instant;

use axum::body::HttpBody;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::{
    AUTHORIZATION, CONTENT_LENGTH, COOKIE, HOST, HeaderName, ORIGIN, REFERER, USER_AGENT,
    X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, HeaderValue};
use axum::middleware::Next;
use axum::response::Response;
use chrono::{SecondsFormat, Utc};
use uuid::Uuid;

use crate::infra::config::AppConfig;
use crate::web::client_ip::{
    ResolvedClientIp, mask_sensitive_query, resolve_client_ip, sanitize_log_header,
};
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

struct HttpRequestAuditMeta {
    method: axum::http::Method,
    path: String,
    query: Option<String>,
    ips: ResolvedClientIp,
    host: Option<String>,
    user_agent: Option<String>,
    origin: Option<String>,
    request_bytes: Option<u64>,
    auth_type: &'static str,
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
    let audit = collect_request_audit(&req);
    let route = format!("{} {}", audit.method, audit.path);
    let started_at = Instant::now();

    let ctx = RequestContext {
        request_id: request_id.clone(),
        route,
        started_at,
        meta,
    };

    let mut response = REQUEST_CONTEXT.scope(ctx, next.run(req)).await;
    log_http_response(&audit, &response, &request_id, started_at);

    if let Some(val) = header_value {
        response.headers_mut().insert(header_name, val);
    }

    response
        .headers_mut()
        .entry(X_CONTENT_TYPE_OPTIONS)
        .or_insert_with(|| HeaderValue::from_static("nosniff"));

    response
}

fn collect_request_audit(req: &Request) -> HttpRequestAuditMeta {
    let headers = req.headers();
    let connect_ip = req
        .extensions()
        .get::<ConnectInfo<std::net::SocketAddr>>()
        .map(|info| info.0.ip());
    let ips = resolve_client_ip(connect_ip, headers);

    HttpRequestAuditMeta {
        method: req.method().clone(),
        path: req.uri().path().to_owned(),
        query: mask_sensitive_query(req.uri().query()),
        ips,
        host: sanitize_log_header(headers.get(HOST), 128),
        user_agent: sanitize_log_header(headers.get(USER_AGENT), 256),
        origin: sanitize_log_header(headers.get(ORIGIN).or_else(|| headers.get(REFERER)), 256),
        request_bytes: parse_content_length(headers),
        auth_type: classify_auth_type(headers),
    }
}

fn parse_content_length(headers: &HeaderMap) -> Option<u64> {
    headers
        .get(CONTENT_LENGTH)
        .and_then(|val| val.to_str().ok())
        .map(str::trim)
        .and_then(|val| val.parse::<u64>().ok())
}

fn classify_auth_type(headers: &HeaderMap) -> &'static str {
    if headers.contains_key("x-telemetry-key") {
        return "telemetry_key";
    }
    if headers.contains_key("x-api-key") {
        return "api_key";
    }
    if let Some(auth) = headers.get(AUTHORIZATION).and_then(|val| val.to_str().ok()) {
        let trimmed = auth.trim_start();
        if trimmed
            .get(..7)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("bearer "))
        {
            return "bearer";
        }
        return "auth_header";
    }
    if headers.contains_key(COOKIE) {
        return "cookie";
    }
    "anonymous"
}

fn log_http_response(
    audit: &HttpRequestAuditMeta,
    response: &Response,
    request_id: &str,
    started_at: Instant,
) {
    let status = response.status().as_u16();
    if status < 400 && !should_log_success_request(&audit.path) {
        return;
    }

    let latency = format_elapsed(started_at);
    let full_path = match audit.query.as_deref() {
        Some(q) => format!("{}?{q}", audit.path),
        None => audit.path.clone(),
    };
    let client_ip = audit.ips.client_ip;
    let peer_ip = audit
        .ips
        .peer_ip
        .filter(|peer| *peer != client_ip)
        .map(|ip| ip.to_string());
    let response_bytes =
        parse_content_length(response.headers()).or_else(|| response.body().size_hint().exact());
    let error_detail = response
        .extensions()
        .get::<ErrorLogDetail>()
        .map(|entry| entry.detail.as_str());

    emit_http_event(
        status,
        &audit.method,
        &full_path,
        &latency,
        request_id,
        client_ip,
        peer_ip.as_deref(),
        audit.request_bytes,
        response_bytes,
        audit.auth_type,
        audit.host.as_deref(),
        audit.origin.as_deref(),
        audit.user_agent.as_deref(),
        error_detail,
    );
}

#[allow(clippy::too_many_arguments)]
fn emit_http_event(
    status: u16,
    method: &axum::http::Method,
    full_path: &str,
    latency: &str,
    request_id: &str,
    client_ip: std::net::IpAddr,
    peer_ip: Option<&str>,
    request_bytes: Option<u64>,
    response_bytes: Option<u64>,
    auth: &str,
    host: Option<&str>,
    origin: Option<&str>,
    ua: Option<&str>,
    error: Option<&str>,
) {
    if status >= 500 {
        tracing::error!(
            target: "http",
            %client_ip,
            peer_ip,
            %latency,
            req_bytes = request_bytes,
            res_bytes = response_bytes,
            auth,
            host,
            origin,
            ua,
            id = %request_id,
            error,
            "{method} {full_path} -> {status}"
        );
    } else if status >= 400 {
        tracing::warn!(
            target: "http",
            %client_ip,
            peer_ip,
            %latency,
            req_bytes = request_bytes,
            res_bytes = response_bytes,
            auth,
            host,
            origin,
            ua,
            id = %request_id,
            error,
            "{method} {full_path} -> {status}"
        );
    } else if is_docs_asset(full_path) {
        tracing::debug!(
            target: "http",
            %client_ip,
            peer_ip,
            %latency,
            req_bytes = request_bytes,
            res_bytes = response_bytes,
            auth,
            host,
            origin,
            ua,
            id = %request_id,
            "{method} {full_path} -> {status}"
        );
    } else {
        tracing::info!(
            target: "http",
            %client_ip,
            peer_ip,
            %latency,
            req_bytes = request_bytes,
            res_bytes = response_bytes,
            auth,
            host,
            origin,
            ua,
            id = %request_id,
            "{method} {full_path} -> {status}"
        );
    }
}

fn should_log_success_request(path: &str) -> bool {
    if is_docs_asset(path) {
        tracing::enabled!(target: "http", tracing::Level::DEBUG)
    } else {
        tracing::enabled!(target: "http", tracing::Level::INFO)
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
