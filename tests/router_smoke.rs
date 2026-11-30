use std::time::Duration;

use _7mc_api::infra::config::{AppConfig, AppMode};
use _7mc_api::infra::db;
use _7mc_api::infra::state::AppState;
use _7mc_api::routes::build_router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use serde_json::Value;
use tower::ServiceExt;

fn test_config(app_env: &str, app_modes: Vec<AppMode>, swagger_enabled: bool) -> AppConfig {
    AppConfig {
        app_env: String::from(app_env),
        prod_env: String::from("production"),
        app_modes,
        app_host: String::from("127.0.0.1"),
        app_port: 3110,
        app_name: String::from("7mc-api"),
        app_version: String::from("0.1.3"),
        app_description: String::from("7-Màu Community Backend API"),
        community_name: String::from("7-Màu Community"),
        app_url: String::from("http://localhost:3110"),
        powered_by: "7-Màu",
        cors_origins: vec![String::from("http://localhost:3000")],
        database_url: String::from("mysql://test:test@127.0.0.1:1/test_db"),
        database_max_connections: 2,
        swagger_enabled,
    }
}

async fn send_get(app: axum::Router, uri: &str) -> (StatusCode, Value) {
    let response = app
        .oneshot(
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("failed to build request"),
        )
        .await
        .expect("router call failed");

    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("failed to read response body");
    let json: Value = serde_json::from_slice(&bytes).expect("response body is not valid JSON");
    (status, json)
}

fn build_test_app(config: AppConfig) -> axum::Router {
    let pool =
        db::connect_lazy(&config, Duration::from_millis(50)).expect("failed to build lazy pool");
    build_router(AppState::new(config, pool))
}

#[tokio::test]
async fn welcome_route_hides_null_meta_and_sensitive_fields() {
    let app = build_test_app(test_config("development", vec![AppMode::Public], false));

    let (status, json) = send_get(app, "/").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["success"], true);
    assert_eq!(json["statusCode"], 200);
    assert_eq!(json["message"], "Welcome to 7-Màu Community API");
    assert!(json.get("meta").is_none());
    assert!(json.get("data").is_none());
    assert!(json.get("errorCode").is_none());
    assert!(json["info"].get("apiVersion").is_none());
    assert!(json["info"].get("environment").is_none());
    assert_eq!(json["info"]["poweredBy"], "7-Màu");
    assert_eq!(json["info"]["route"], "GET /");
}

#[tokio::test]
async fn unknown_route_returns_route_not_found_code() {
    let app = build_test_app(test_config("development", vec![AppMode::Public], false));

    let (status, json) = send_get(app, "/does-not-exist").await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(json["success"], false);
    assert_eq!(json["statusCode"], 404);
    assert_eq!(json["errorCode"], "ROUTE_NOT_FOUND");
    assert_eq!(json["message"], "Route not found");
    assert!(json.get("meta").is_none());
}

#[tokio::test]
async fn mode_isolation_hides_unmounted_surfaces() {
    let public_app = build_test_app(test_config("development", vec![AppMode::Public], false));

    let (internal_status, internal_json) = send_get(public_app.clone(), "/internal/health").await;
    assert_eq!(internal_status, StatusCode::NOT_FOUND);
    assert_eq!(internal_json["errorCode"], "ROUTE_NOT_FOUND");

    let (server_status, _) = send_get(public_app, "/server/health").await;
    assert_eq!(server_status, StatusCode::NOT_FOUND);

    let server_app = build_test_app(test_config("production", vec![AppMode::Server], false));

    let (v2_status, _) = send_get(server_app.clone(), "/v2/health").await;
    assert_eq!(v2_status, StatusCode::NOT_FOUND);

    let (docs_status, _) = send_get(server_app, "/docs").await;
    assert_eq!(docs_status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn production_health_hides_db_error_details_when_unavailable() {
    let prod_app = build_test_app(test_config("production", vec![AppMode::Public], false));

    let (status, json) = send_get(prod_app, "/v2/health").await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(json["success"], false);
    assert_eq!(json["statusCode"], 503);
    assert_eq!(json["data"]["status"], "degraded");
    assert_eq!(json["data"]["mode"], "public");
    assert_eq!(json["data"]["mariadb"]["status"], "down");
    assert!(json["data"]["mariadb"].get("error").is_none());
}
