use std::time::Instant;

use axum::extract::{Request, State};
use axum::http::HeaderValue;
use axum::http::header::HeaderName;
use axum::middleware::Next;
use axum::response::Response;
use chrono::Utc;
use uuid::Uuid;

use crate::core::config::AppConfig;
use crate::core::response::ResponseInfo;

#[derive(Clone, Debug)]
pub struct RequestMetaConfig {
    pub app_version: String,
    pub service: String,
    pub environment: String,
    pub powered_by: String,
}

impl From<&AppConfig> for RequestMetaConfig {
    fn from(config: &AppConfig) -> Self {
        Self {
            app_version: config.app_version.clone(),
            service: config.app_name.clone(),
            environment: config.app_env.clone(),
            powered_by: config.powered_by.clone(),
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
        .filter(|val| !val.is_empty())
        .map_or_else(|| Uuid::now_v7().to_string(), ToOwned::to_owned);

    let route = format!("{} {}", req.method(), req.uri().path());
    let ctx = RequestContext {
        request_id: request_id.clone(),
        route,
        started_at: Instant::now(),
        meta,
    };

    let mut response = REQUEST_CONTEXT.scope(ctx, next.run(req)).await;
    if let Ok(header_val) = HeaderValue::from_str(&request_id) {
        response.headers_mut().insert(header_name, header_val);
    }
    response
}

pub fn current_response_info() -> Option<ResponseInfo> {
    REQUEST_CONTEXT
        .try_with(|ctx| {
            let elapsed_ms = ctx.started_at.elapsed().as_millis();
            ResponseInfo {
                api_version: ctx.meta.app_version.clone(),
                service: ctx.meta.service.clone(),
                environment: ctx.meta.environment.clone(),
                route: ctx.route.clone(),
                request_id: ctx.request_id.clone(),
                timestamp: Utc::now().to_rfc3339(),
                response_time: format!("{elapsed_ms}ms"),
                powered_by: ctx.meta.powered_by.clone(),
            }
        })
        .ok()
}

pub fn is_production_context() -> bool {
    REQUEST_CONTEXT
        .try_with(|ctx| ctx.meta.environment == "production")
        .is_ok_and(|is_prod| is_prod)
}
