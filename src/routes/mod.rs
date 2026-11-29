use std::time::Duration;

use axum::Router;
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware;
use tower_http::compression::CompressionLayer;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use utoipa_scalar::{Scalar, Servable};
use utoipa_swagger_ui::SwaggerUi;

use crate::core::error::AppError;
use crate::core::middleware::{RequestMetaConfig, request_context_middleware};
use crate::features::health::handler;
use crate::state::AppState;

#[derive(OpenApi)]
#[openapi(
    info(
        title = env!("CARGO_PKG_NAME"),
        version = env!("CARGO_PKG_VERSION"),
        description = env!("CARGO_PKG_DESCRIPTION")
    ),
    tags(
        (name = "System", description = "Service metadata"),
        (name = "Health", description = "MariaDB and service health checks")
    )
)]
struct ApiDoc;

pub fn build_router(state: AppState) -> Router {
    let (api_router, mut openapi) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(handler::root))
        .routes(routes!(handler::health))
        .routes(routes!(handler::health_v2))
        .routes(routes!(handler::readiness))
        .routes(routes!(handler::liveness))
        .split_for_parts();

    openapi.info.title.clone_from(&state.config.app_name);
    openapi.info.version.clone_from(&state.config.app_version);
    openapi.info.description = Some(state.config.app_description.clone());

    let mut router = api_router;
    if state.config.swagger_enabled {
        router = router
            .merge(SwaggerUi::new("/docs").url("/api-docs/openapi.json", openapi.clone()))
            .merge(Scalar::with_url("/scalar", openapi));
    }

    let allowed_origins: Vec<HeaderValue> = state
        .config
        .cors_origins
        .iter()
        .filter_map(|origin| HeaderValue::from_str(origin).ok())
        .collect();

    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(allowed_origins))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE, header::ACCEPT])
        .allow_credentials(true);

    let meta_config = RequestMetaConfig::from(state.config.as_ref());

    router
        .fallback(not_found_handler)
        .with_state(state)
        .layer(middleware::from_fn_with_state(
            meta_config,
            request_context_middleware,
        ))
        .layer(TraceLayer::new_for_http())
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(30),
        ))
        .layer(CompressionLayer::new())
        .layer(cors)
}

async fn not_found_handler() -> AppError {
    AppError::NotFound(String::from("Route not found"))
}
