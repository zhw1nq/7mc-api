use axum::extract::State;
use axum::http::StatusCode;

use crate::core::db;
use crate::core::response::{ApiJson, ApiResponse};
use crate::features::health::dto::{
    DbHealthStatus, HealthResponse, LivenessResponse, RootInfoResponse,
};
use crate::state::AppState;

#[utoipa::path(
    get,
    path = "/",
    tag = "System",
    responses(
        (status = 200, description = "Service info", body = ApiResponse<RootInfoResponse>)
    )
)]
pub async fn root(State(state): State<AppState>) -> ApiJson<RootInfoResponse> {
    ApiJson::ok(RootInfoResponse {
        service: state.config.app_name.clone(),
        community: state.config.community_name.clone(),
        version: state.config.app_version.clone(),
        environment: state.config.app_env.clone(),
        url: state.config.app_url.clone(),
    })
}

#[utoipa::path(
    get,
    path = "/health",
    tag = "Health",
    responses(
        (status = 200, description = "All checks healthy", body = ApiResponse<HealthResponse>),
        (status = 503, description = "Service degraded", body = ApiResponse<HealthResponse>)
    )
)]
pub async fn health(State(state): State<AppState>) -> ApiJson<HealthResponse> {
    check_mariadb(&state).await
}

#[utoipa::path(
    get,
    path = "/v2/health",
    tag = "Health",
    responses(
        (status = 200, description = "All checks healthy", body = ApiResponse<HealthResponse>),
        (status = 503, description = "Service degraded", body = ApiResponse<HealthResponse>)
    )
)]
pub async fn health_v2(State(state): State<AppState>) -> ApiJson<HealthResponse> {
    check_mariadb(&state).await
}

#[utoipa::path(
    get,
    path = "/health/ready",
    tag = "Health",
    responses(
        (status = 200, description = "Service ready", body = ApiResponse<HealthResponse>),
        (status = 503, description = "Service not ready", body = ApiResponse<HealthResponse>)
    )
)]
pub async fn readiness(State(state): State<AppState>) -> ApiJson<HealthResponse> {
    check_mariadb(&state).await
}

#[utoipa::path(
    get,
    path = "/health/live",
    tag = "Health",
    responses(
        (status = 200, description = "Service alive", body = ApiResponse<LivenessResponse>)
    )
)]
pub async fn liveness() -> ApiJson<LivenessResponse> {
    ApiJson::ok(LivenessResponse {
        status: String::from("ok"),
    })
}

async fn check_mariadb(state: &AppState) -> ApiJson<HealthResponse> {
    match db::ping(&state.db).await {
        Ok(latency_ms) => ApiJson::ok(HealthResponse {
            status: String::from("ok"),
            mariadb: DbHealthStatus {
                status: String::from("up"),
                driver: String::from("mariadb"),
                latency_ms: Some(latency_ms),
                error: None,
            },
        }),
        Err(err) => {
            tracing::error!(error = %err, "MariaDB health ping failed");
            let error_msg = if state.config.is_production() {
                None
            } else {
                Some(err.to_string())
            };
            ApiJson::with_status(
                StatusCode::SERVICE_UNAVAILABLE,
                HealthResponse {
                    status: String::from("degraded"),
                    mariadb: DbHealthStatus {
                        status: String::from("down"),
                        driver: String::from("mariadb"),
                        latency_ms: None,
                        error: error_msg,
                    },
                },
                "Service degraded",
            )
        }
    }
}
