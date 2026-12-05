mod internal;
mod public;
mod server;

use std::time::Duration;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware;
use socketioxide::layer::SocketIoLayer;
use tower_http::compression::predicate::{DefaultPredicate, Predicate, SizeAbove};
use tower_http::compression::{CompressionLayer, CompressionLevel};
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::timeout::TimeoutLayer;
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use utoipa_scalar::{Scalar, Servable};
use utoipa_swagger_ui::SwaggerUi;

use crate::features::health::handler;
use crate::infra::state::AppState;
use crate::web::domain_guard::domain_guard_middleware;
use crate::web::error::AppError;
use crate::web::middleware::{RequestMetaConfig, request_context_middleware};

#[derive(OpenApi)]
#[openapi(
    info(
        title = env!("CARGO_PKG_NAME"),
        version = env!("CARGO_PKG_VERSION"),
        description = env!("CARGO_PKG_DESCRIPTION")
    ),
    tags(
        (name = "System", description = "Service welcome")
    )
)]
struct ApiDoc;

pub fn build_router(state: AppState, cs2_bridge_layer: Option<SocketIoLayer>) -> Router {
    let mut api_builder =
        OpenApiRouter::with_openapi(ApiDoc::openapi()).routes(routes!(handler::root));

    if state.config.is_public() {
        api_builder = api_builder.merge(public::router(&state.config));
    }
    if state.config.is_internal() {
        api_builder = api_builder.merge(internal::router(&state.config));
    }
    if state.config.is_server() {
        api_builder = api_builder.merge(server::router());
    }

    let (api_router, mut openapi) = api_builder.split_for_parts();

    openapi.info.title.clone_from(&state.config.app_name);
    openapi.info.version.clone_from(&state.config.app_version);
    openapi.info.description = Some(state.config.app_description.clone());

    let mut router = api_router;
    if state.config.swagger_enabled {
        router = router
            .merge(SwaggerUi::new("/docs").url("/api-docs/openapi.json", openapi.clone()))
            .merge(Scalar::with_url("/scalar", openapi));
    }

    let enable_browser_cors = state.config.is_public() || state.config.is_internal();
    let allowed_origins: Vec<HeaderValue> = state
        .config
        .cors_origins
        .iter()
        .filter_map(|origin| HeaderValue::from_str(origin).ok())
        .collect();

    let meta_config = RequestMetaConfig::from(state.config.as_ref());
    let domains = state.config.domains.clone();
    let cs2_bridge = state.cs2_bridge.clone();

    let compression = CompressionLayer::new()
        .quality(CompressionLevel::Fastest)
        .compress_when(DefaultPredicate::new().and(SizeAbove::new(1024)));

    let router = router
        .fallback(not_found_handler)
        .with_state(state)
        .layer(DefaultBodyLimit::max(2 * 1024 * 1024))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(30),
        ))
        .layer(middleware::from_fn_with_state(
            meta_config,
            request_context_middleware,
        ))
        .layer(compression);

    let router = if let Some(bridge_layer) = cs2_bridge_layer {
        router
            .layer(bridge_layer)
            .layer(middleware::from_fn_with_state(
                cs2_bridge,
                crate::features::cs2_bridge::gateway::http_guard_middleware,
            ))
    } else {
        router
    };

    let router = if enable_browser_cors {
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
            .allow_headers([
                header::AUTHORIZATION,
                header::CONTENT_TYPE,
                header::ACCEPT,
                header::IF_MATCH,
                header::IF_NONE_MATCH,
                HeaderName::from_static("x-api-key"),
            ])
            .expose_headers([header::ETAG])
            .allow_credentials(true);
        router.layer(cors)
    } else {
        router
    };

    router.layer(middleware::from_fn_with_state(
        domains,
        domain_guard_middleware,
    ))
}

async fn not_found_handler() -> AppError {
    AppError::RouteNotFound(String::from("Route not found"))
}
