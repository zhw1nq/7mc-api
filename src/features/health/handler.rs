use axum::extract::State;
use axum::http::StatusCode;

use crate::features::health::dto::{DbHealthStatus, HealthResponse};
use crate::infra::config::AppMode;
use crate::infra::db;
use crate::infra::state::AppState;
use crate::web::response::{ApiJson, ApiResponse, EmptyData};

#[utoipa::path(
    get,
    path = "/",
    tag = "System",
    responses(
        (status = 200, description = "Welcome message", body = ApiResponse<EmptyData>)
    )
)]
pub async fn root(State(state): State<AppState>) -> ApiJson<EmptyData> {
    ApiJson::message(format!("Welcome to {} API", state.config.community_name))
}

#[utoipa::path(
    get,
    path = "/v2/health",
    tag = "Public",
    responses(
        (status = 200, description = "Public API healthy", body = ApiResponse<HealthResponse>),
        (status = 503, description = "Service degraded", body = ApiResponse<HealthResponse>)
    )
)]
pub async fn health_public(State(state): State<AppState>) -> ApiJson<HealthResponse> {
    check_mariadb(&state, AppMode::Public).await
}

#[utoipa::path(
    get,
    path = "/internal/health",
    tag = "Internal",
    responses(
        (status = 200, description = "Internal API healthy", body = ApiResponse<HealthResponse>),
        (status = 503, description = "Service degraded", body = ApiResponse<HealthResponse>)
    )
)]
pub async fn health_internal(State(state): State<AppState>) -> ApiJson<HealthResponse> {
    check_mariadb(&state, AppMode::Internal).await
}

#[utoipa::path(
    get,
    path = "/server/health",
    tag = "Server",
    responses(
        (status = 200, description = "Game server API healthy", body = ApiResponse<HealthResponse>),
        (status = 503, description = "Service degraded", body = ApiResponse<HealthResponse>)
    )
)]
pub async fn health_server(State(state): State<AppState>) -> ApiJson<HealthResponse> {
    check_mariadb(&state, AppMode::Server).await
}

async fn check_mariadb(state: &AppState, mode: AppMode) -> ApiJson<HealthResponse> {
    let mode_label = Some(mode.as_str().to_owned());
    match db::ping(&state.db).await {
        Ok(latency_ms) => ApiJson::ok(HealthResponse {
            status: String::from("ok"),
            mode: mode_label,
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
                    mode: mode_label,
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
