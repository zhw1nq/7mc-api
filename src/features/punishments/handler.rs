use axum::extract::State;
use axum::http::StatusCode;
use garde::Validate;

use crate::features::punishments::dto::{
    CheckIpQuery, CheckPunishmentQuery, CreatePunishmentRequest, IpPunishmentCheckResult,
    PunishmentCheckResult, PunishmentResponse, PunishmentSyncResult, RevokePunishmentRequest,
    RevokePunishmentResult,
};
use crate::features::punishments::service::PunishmentsServiceError;
use crate::infra::state::AppState;
use crate::web::auth::RequireServerKey;
use crate::web::error::AppError;
use crate::web::extractors::{AppQuery, AppValid};
use crate::web::response::{ApiFieldError, ApiJson, ApiResponse};

#[utoipa::path(
    get,
    path = "/server/punishments/sync",
    tag = "Server - Punishments",
    responses(
        (status = 200, description = "Preloaded active punishments result", body = ApiResponse<PunishmentSyncResult>),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Database error")
    )
)]
pub async fn sync_punishments(
    _server: RequireServerKey,
    State(state): State<AppState>,
) -> Result<ApiJson<PunishmentSyncResult>, AppError> {
    let data = state
        .punishments
        .sync_punishments()
        .await
        .map_err(map_punishments_error)?;
    Ok(ApiJson::ok(data))
}

#[utoipa::path(
    get,
    path = "/server/punishments/check",
    tag = "Server - Punishments",
    params(CheckPunishmentQuery),
    responses(
        (status = 200, description = "Active punishments check result", body = ApiResponse<PunishmentCheckResult>),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Validation error"),
        (status = 500, description = "Database error")
    )
)]
pub async fn check_player_punishments(
    _server: RequireServerKey,
    State(state): State<AppState>,
    AppQuery(query): AppQuery<CheckPunishmentQuery>,
) -> Result<ApiJson<PunishmentCheckResult>, AppError> {
    query
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let data = state
        .punishments
        .check_player(&query.steam_id64)
        .await
        .map_err(map_punishments_error)?;
    Ok(ApiJson::ok(data))
}

#[utoipa::path(
    get,
    path = "/server/punishments/check-ip",
    tag = "Server - Punishments",
    params(CheckIpQuery),
    responses(
        (status = 200, description = "Active IP ban check result", body = ApiResponse<IpPunishmentCheckResult>),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Validation error"),
        (status = 500, description = "Database error")
    )
)]
pub async fn check_ip_punishments(
    _server: RequireServerKey,
    State(state): State<AppState>,
    AppQuery(query): AppQuery<CheckIpQuery>,
) -> Result<ApiJson<IpPunishmentCheckResult>, AppError> {
    query
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let data = state
        .punishments
        .check_ip(&query.ip)
        .await
        .map_err(map_punishments_error)?;
    Ok(ApiJson::ok(data))
}

#[utoipa::path(
    post,
    path = "/server/punishments",
    tag = "Server - Punishments",
    request_body = CreatePunishmentRequest,
    responses(
        (status = 201, description = "Punishment successfully created", body = ApiResponse<PunishmentResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Validation error"),
        (status = 500, description = "Database error")
    )
)]
pub async fn create_punishment(
    _server: RequireServerKey,
    State(state): State<AppState>,
    AppValid(body): AppValid<CreatePunishmentRequest>,
) -> Result<ApiJson<PunishmentResponse>, AppError> {
    let data = state
        .punishments
        .create_punishment(body)
        .await
        .map_err(map_punishments_error)?;
    Ok(ApiJson::with_status(
        StatusCode::CREATED,
        data,
        "Punishment successfully created",
    ))
}

#[utoipa::path(
    post,
    path = "/server/punishments/revoke",
    tag = "Server - Punishments",
    request_body = RevokePunishmentRequest,
    responses(
        (status = 200, description = "Revocation result", body = ApiResponse<RevokePunishmentResult>),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Validation error"),
        (status = 500, description = "Database error")
    )
)]
pub async fn revoke_punishment(
    _server: RequireServerKey,
    State(state): State<AppState>,
    AppValid(body): AppValid<RevokePunishmentRequest>,
) -> Result<ApiJson<RevokePunishmentResult>, AppError> {
    let data = state
        .punishments
        .revoke_punishment(body)
        .await
        .map_err(map_punishments_error)?;
    Ok(ApiJson::ok(data))
}

fn map_punishments_error(err: PunishmentsServiceError) -> AppError {
    match err {
        PunishmentsServiceError::InvalidDuration => AppError::Validation(vec![ApiFieldError {
            field: String::from("duration"),
            message: String::from("Duration exceeds valid timestamp range"),
            code: None,
        }]),
        PunishmentsServiceError::Database(db_err) => AppError::Database(db_err),
    }
}

fn map_validation_errors(report: &garde::Report) -> AppError {
    let errors = report
        .iter()
        .map(|(path, err)| ApiFieldError {
            field: path.to_string(),
            message: err.message().to_owned(),
            code: None,
        })
        .collect();
    AppError::Validation(errors)
}
