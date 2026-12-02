use axum::extract::{Path, State};
use garde::Validate;

use crate::features::vipcore::dto::{
    PlayerVipcoreModelsResponse, VipcoreIdentifierParam, VipcoreModelsData, VipcoreMvpsData,
    VipcorePurgeResponse, VipcoreWeaponsData,
};
use crate::features::vipcore::service::VipcoreServiceError;
use crate::infra::state::AppState;
use crate::web::auth::{RequireAdmin, RequireServerKey};
use crate::web::error::AppError;
use crate::web::response::{ApiFieldError, ApiJson, ApiResponse};

#[utoipa::path(
    get,
    path = "/server/vipcore/models/catalog",
    tag = "Server - VIP Core",
    responses(
        (status = 200, description = "VIP Core models catalog retrieved", body = ApiResponse<VipcoreModelsData>),
        (status = 401, description = "Unauthorized"),
        (status = 502, description = "VIP Core CDN upstream failure"),
        (status = 503, description = "VIP Core service unavailable")
    )
)]
pub async fn get_server_vipcore_models_catalog(
    _server: RequireServerKey,
    State(state): State<AppState>,
) -> Result<ApiJson<VipcoreModelsData>, AppError> {
    let data = state
        .vipcore
        .get_models()
        .await
        .map_err(map_vipcore_error)?;
    Ok(ApiJson::ok(data.as_ref().clone()))
}

#[utoipa::path(
    get,
    path = "/server/vipcore/models/{identifier}",
    tag = "Server - VIP Core",
    params(VipcoreIdentifierParam),
    responses(
        (status = 200, description = "Equipped player models retrieved or null if unset", body = ApiResponse<Option<PlayerVipcoreModelsResponse>>),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Invalid Steam identifier"),
        (status = 502, description = "VIP Core CDN upstream failure"),
        (status = 503, description = "VIP Core service unavailable")
    )
)]
pub async fn get_server_vipcore_player_models(
    _server: RequireServerKey,
    State(state): State<AppState>,
    Path(param): Path<VipcoreIdentifierParam>,
) -> Result<ApiJson<Option<PlayerVipcoreModelsResponse>>, AppError> {
    let identifier = validate_identifier(&param)?;
    let data = state
        .vipcore
        .get_player_model(&identifier)
        .await
        .map_err(map_vipcore_error)?;
    Ok(ApiJson::ok(data))
}

#[utoipa::path(
    get,
    path = "/internal/vipcore/data/models",
    tag = "Internal - VIP Core",
    responses(
        (status = 200, description = "VIP Core player models retrieved", body = ApiResponse<VipcoreModelsData>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 502, description = "VIP Core CDN upstream failure"),
        (status = 503, description = "VIP Core service unavailable")
    )
)]
pub async fn get_internal_vipcore_models(
    admin: RequireAdmin,
    State(state): State<AppState>,
) -> Result<ApiJson<VipcoreModelsData>, AppError> {
    admin.require(&["vipcore.read"])?;
    let data = state
        .vipcore
        .get_models()
        .await
        .map_err(map_vipcore_error)?;
    Ok(ApiJson::ok(data.as_ref().clone()))
}

#[utoipa::path(
    get,
    path = "/internal/vipcore/data/mvps",
    tag = "Internal - VIP Core",
    responses(
        (status = 200, description = "VIP Core MVP tracks retrieved", body = ApiResponse<VipcoreMvpsData>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 502, description = "VIP Core CDN upstream failure"),
        (status = 503, description = "VIP Core service unavailable")
    )
)]
pub async fn get_internal_vipcore_mvps(
    admin: RequireAdmin,
    State(state): State<AppState>,
) -> Result<ApiJson<VipcoreMvpsData>, AppError> {
    admin.require(&["vipcore.read"])?;
    let data = state.vipcore.get_mvps().await.map_err(map_vipcore_error)?;
    Ok(ApiJson::ok(data))
}

#[utoipa::path(
    get,
    path = "/internal/vipcore/data/weapons",
    tag = "Internal - VIP Core",
    responses(
        (status = 200, description = "VIP Core weapons retrieved", body = ApiResponse<VipcoreWeaponsData>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 502, description = "VIP Core CDN upstream failure"),
        (status = 503, description = "VIP Core service unavailable")
    )
)]
pub async fn get_internal_vipcore_weapons(
    admin: RequireAdmin,
    State(state): State<AppState>,
) -> Result<ApiJson<VipcoreWeaponsData>, AppError> {
    admin.require(&["vipcore.read"])?;
    let data = state
        .vipcore
        .get_weapons()
        .await
        .map_err(map_vipcore_error)?;
    Ok(ApiJson::ok(data))
}

#[utoipa::path(
    delete,
    path = "/internal/vipcore/data/cache",
    tag = "Internal - VIP Core",
    responses(
        (status = 200, description = "VIP Core cache purged", body = ApiResponse<VipcorePurgeResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden")
    )
)]
pub async fn purge_vipcore_cache(
    admin: RequireAdmin,
    State(state): State<AppState>,
) -> Result<ApiJson<VipcorePurgeResponse>, AppError> {
    admin.require(&["vipcore.cache.invalidate"])?;
    let result = state.vipcore.purge_cache().await;
    Ok(ApiJson::ok(result))
}

fn validate_identifier(param: &VipcoreIdentifierParam) -> Result<String, AppError> {
    let trimmed = param.identifier.trim().to_owned();
    let normalized = VipcoreIdentifierParam {
        identifier: trimmed.clone(),
    };
    normalized
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    Ok(trimmed)
}

fn map_vipcore_error(err: VipcoreServiceError) -> AppError {
    match err {
        VipcoreServiceError::InvalidIdentifier => AppError::Validation(vec![ApiFieldError {
            field: String::from("identifier"),
            message: String::from("Invalid Steam identifier"),
            code: None,
        }]),
        VipcoreServiceError::NotFound => {
            AppError::NotFound(String::from("VIPCore resource not found on CDN"))
        }
        VipcoreServiceError::CircuitOpen => AppError::ServiceUnavailable(String::from(
            "VIPCore CDN service is temporarily unavailable",
        )),
        VipcoreServiceError::RateLimited => {
            AppError::TooManyRequests(String::from("VIPCore CDN concurrency limit reached"))
        }
        VipcoreServiceError::UpstreamHttp(_)
        | VipcoreServiceError::InvalidPayload
        | VipcoreServiceError::Transport => {
            AppError::BadGateway(String::from("VIPCore CDN upstream request failed"))
        }
        VipcoreServiceError::Database(db_err) => AppError::Database(db_err),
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
