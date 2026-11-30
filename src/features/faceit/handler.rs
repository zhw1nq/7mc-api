use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Response};
use garde::Validate;

use crate::features::faceit::dto::{
    BasicFaceitData, FaceitAvatarQuery, FaceitAvatarResponse, FaceitBansSummary,
    FaceitBatchLookupRequest, FaceitCs2Stats, FaceitGameServerPlayerSummary, FaceitHistoryQuery,
    FaceitInternalLookupResult, FaceitLookupParam, FaceitLookupResult, FaceitMatchHistoryItem,
};
use crate::features::faceit::service::FaceitServiceError;
use crate::infra::state::AppState;
use crate::web::auth::{RequireApiKey, RequireJwt, RequireServerKey};
use crate::web::error::AppError;
use crate::web::proxy::proxy_image;
use crate::web::response::{ApiFieldError, ApiJson, ApiResponse};

#[utoipa::path(
    get,
    path = "/internal/basic/faceit/{identifier}",
    tag = "Internal Basic",
    params(FaceitLookupParam),
    responses(
        (status = 200, description = "Basic FACEIT profile retrieved", body = ApiResponse<BasicFaceitData>),
        (status = 404, description = "FACEIT player not found"),
        (status = 422, description = "Invalid identifier"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "FACEIT upstream failure"),
        (status = 503, description = "FACEIT service unavailable")
    )
)]
pub async fn get_basic_faceit(
    State(state): State<AppState>,
    Path(param): Path<FaceitLookupParam>,
) -> Result<ApiJson<BasicFaceitData>, AppError> {
    let identifier = validate_identifier(&param)?;
    let data = state
        .faceit
        .get_basic_faceit(&identifier)
        .await
        .map_err(|err| map_faceit_error(err, &identifier))?;

    Ok(ApiJson::ok(data).with_cache(&state.config.cache_control.json.basic_faceit))
}

#[utoipa::path(
    get,
    path = "/internal/faceit/{identifier}",
    tag = "Internal - FACEIT",
    params(FaceitLookupParam),
    responses(
        (status = 200, description = "FACEIT internal profile retrieved", body = ApiResponse<FaceitInternalLookupResult>),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "FACEIT player not found"),
        (status = 422, description = "Invalid identifier"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "FACEIT upstream failure"),
        (status = 503, description = "FACEIT service unavailable")
    )
)]
pub async fn get_internal_faceit_profile(
    RequireJwt(_claims): RequireJwt,
    State(state): State<AppState>,
    Path(param): Path<FaceitLookupParam>,
) -> Result<ApiJson<FaceitInternalLookupResult>, AppError> {
    let identifier = validate_identifier(&param)?;
    let base_url = state.config.app_url.trim_end_matches('/');
    let proxy_prefix = format!("{base_url}/internal/faceit/avatar");

    let data = Box::pin(
        state
            .faceit
            .get_internal_lookup_data(&identifier, &proxy_prefix),
    )
    .await
    .map_err(|err| map_faceit_error(err, &identifier))?;

    Ok(ApiJson::ok(data).with_cache(&state.config.cache_control.json.faceit))
}

#[utoipa::path(
    get,
    path = "/internal/faceit/{identifier}/stats",
    tag = "Internal - FACEIT",
    params(FaceitLookupParam),
    responses(
        (status = 200, description = "FACEIT CS2 statistics retrieved", body = ApiResponse<FaceitCs2Stats>),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "FACEIT statistics not found"),
        (status = 422, description = "Invalid identifier"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "FACEIT upstream failure"),
        (status = 503, description = "FACEIT service unavailable")
    )
)]
pub async fn get_internal_faceit_stats(
    RequireJwt(_claims): RequireJwt,
    State(state): State<AppState>,
    Path(param): Path<FaceitLookupParam>,
) -> Result<ApiJson<FaceitCs2Stats>, AppError> {
    let identifier = validate_identifier(&param)?;
    let data = state
        .faceit
        .get_player_stats(&identifier)
        .await
        .map_err(|err| map_faceit_error(err, &identifier))?;

    Ok(ApiJson::ok(data).with_cache(&state.config.cache_control.json.faceit))
}

#[utoipa::path(
    get,
    path = "/internal/faceit/{identifier}/bans",
    tag = "Internal - FACEIT",
    params(FaceitLookupParam),
    responses(
        (status = 200, description = "FACEIT bans retrieved", body = ApiResponse<FaceitBansSummary>),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "FACEIT bans not found"),
        (status = 422, description = "Invalid identifier"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "FACEIT upstream failure"),
        (status = 503, description = "FACEIT service unavailable")
    )
)]
pub async fn get_internal_faceit_bans(
    RequireJwt(_claims): RequireJwt,
    State(state): State<AppState>,
    Path(param): Path<FaceitLookupParam>,
) -> Result<ApiJson<FaceitBansSummary>, AppError> {
    let identifier = validate_identifier(&param)?;
    let data = state
        .faceit
        .get_player_bans(&identifier)
        .await
        .map_err(|err| map_faceit_error(err, &identifier))?;

    Ok(ApiJson::ok(data).with_cache(&state.config.cache_control.json.faceit))
}

#[utoipa::path(
    get,
    path = "/internal/faceit/{identifier}/history",
    tag = "Internal - FACEIT",
    params(FaceitLookupParam, FaceitHistoryQuery),
    responses(
        (status = 200, description = "FACEIT match history retrieved", body = ApiResponse<Vec<FaceitMatchHistoryItem>>),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "FACEIT match history not found"),
        (status = 422, description = "Invalid request parameters"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "FACEIT upstream failure"),
        (status = 503, description = "FACEIT service unavailable")
    )
)]
pub async fn get_internal_faceit_history(
    RequireJwt(_claims): RequireJwt,
    State(state): State<AppState>,
    Path(param): Path<FaceitLookupParam>,
    Query(query): Query<FaceitHistoryQuery>,
) -> Result<ApiJson<Vec<FaceitMatchHistoryItem>>, AppError> {
    query
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let identifier = validate_identifier(&param)?;
    let limit = resolve_history_limit(&state, &query)?;
    let data = state
        .faceit
        .get_player_history(&identifier, limit)
        .await
        .map_err(|err| map_faceit_error(err, &identifier))?;

    Ok(ApiJson::ok(data).with_cache(&state.config.cache_control.json.faceit))
}

#[utoipa::path(
    get,
    path = "/internal/faceit/avatar/{identifier}",
    tag = "Internal - FACEIT",
    params(FaceitLookupParam, FaceitAvatarQuery),
    responses(
        (status = 200, description = "FACEIT avatar metadata retrieved or raw image stream"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "FACEIT avatar not found"),
        (status = 422, description = "Invalid request parameters"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "FACEIT upstream failure"),
        (status = 503, description = "FACEIT service unavailable")
    )
)]
pub async fn get_internal_faceit_avatar(
    RequireJwt(_claims): RequireJwt,
    State(state): State<AppState>,
    Path(param): Path<FaceitLookupParam>,
    Query(query): Query<FaceitAvatarQuery>,
) -> Result<Response, AppError> {
    let base_url = state.config.app_url.trim_end_matches('/');
    let proxy_prefix = format!("{base_url}/internal/faceit/avatar");
    Box::pin(serve_avatar(&state, &param, &query, &proxy_prefix)).await
}

#[utoipa::path(
    get,
    path = "/v2/faceit/{identifier}",
    tag = "Public - FACEIT",
    params(FaceitLookupParam),
    responses(
        (status = 200, description = "FACEIT profile retrieved", body = ApiResponse<FaceitLookupResult>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "FACEIT player not found"),
        (status = 422, description = "Invalid identifier"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "FACEIT upstream failure"),
        (status = 503, description = "FACEIT service unavailable")
    )
)]
pub async fn get_public_faceit_profile(
    api_key: RequireApiKey,
    State(state): State<AppState>,
    Path(param): Path<FaceitLookupParam>,
) -> Result<ApiJson<FaceitLookupResult>, AppError> {
    api_key.require(&["faceit:profile:read"])?;
    let identifier = validate_identifier(&param)?;
    let base_url = state.config.app_url.trim_end_matches('/');
    let proxy_prefix = format!("{base_url}/v2/faceit/avatar");

    let data = Box::pin(state.faceit.get_lookup_data(&identifier, &proxy_prefix))
        .await
        .map_err(|err| map_faceit_error(err, &identifier))?;

    Ok(ApiJson::ok(data).with_cache(&state.config.cache_control.json.faceit))
}

#[utoipa::path(
    get,
    path = "/v2/faceit/{identifier}/stats",
    tag = "Public - FACEIT",
    params(FaceitLookupParam),
    responses(
        (status = 200, description = "FACEIT CS2 statistics retrieved", body = ApiResponse<FaceitCs2Stats>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "FACEIT statistics not found"),
        (status = 422, description = "Invalid identifier"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "FACEIT upstream failure"),
        (status = 503, description = "FACEIT service unavailable")
    )
)]
pub async fn get_public_faceit_stats(
    api_key: RequireApiKey,
    State(state): State<AppState>,
    Path(param): Path<FaceitLookupParam>,
) -> Result<ApiJson<FaceitCs2Stats>, AppError> {
    api_key.require(&["faceit:profile:read"])?;
    let identifier = validate_identifier(&param)?;
    let data = state
        .faceit
        .get_player_stats(&identifier)
        .await
        .map_err(|err| map_faceit_error(err, &identifier))?;

    Ok(ApiJson::ok(data).with_cache(&state.config.cache_control.json.faceit))
}

#[utoipa::path(
    get,
    path = "/v2/faceit/{identifier}/bans",
    tag = "Public - FACEIT",
    params(FaceitLookupParam),
    responses(
        (status = 200, description = "FACEIT bans retrieved", body = ApiResponse<FaceitBansSummary>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "FACEIT bans not found"),
        (status = 422, description = "Invalid identifier"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "FACEIT upstream failure"),
        (status = 503, description = "FACEIT service unavailable")
    )
)]
pub async fn get_public_faceit_bans(
    api_key: RequireApiKey,
    State(state): State<AppState>,
    Path(param): Path<FaceitLookupParam>,
) -> Result<ApiJson<FaceitBansSummary>, AppError> {
    api_key.require(&["faceit:profile:read"])?;
    let identifier = validate_identifier(&param)?;
    let data = state
        .faceit
        .get_player_bans(&identifier)
        .await
        .map_err(|err| map_faceit_error(err, &identifier))?;

    Ok(ApiJson::ok(data).with_cache(&state.config.cache_control.json.faceit))
}

#[utoipa::path(
    get,
    path = "/v2/faceit/{identifier}/history",
    tag = "Public - FACEIT",
    params(FaceitLookupParam, FaceitHistoryQuery),
    responses(
        (status = 200, description = "FACEIT match history retrieved", body = ApiResponse<Vec<FaceitMatchHistoryItem>>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "FACEIT match history not found"),
        (status = 422, description = "Invalid request parameters"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "FACEIT upstream failure"),
        (status = 503, description = "FACEIT service unavailable")
    )
)]
pub async fn get_public_faceit_history(
    api_key: RequireApiKey,
    State(state): State<AppState>,
    Path(param): Path<FaceitLookupParam>,
    Query(query): Query<FaceitHistoryQuery>,
) -> Result<ApiJson<Vec<FaceitMatchHistoryItem>>, AppError> {
    api_key.require(&["faceit:profile:read"])?;
    query
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let identifier = validate_identifier(&param)?;
    let limit = resolve_history_limit(&state, &query)?;
    let data = state
        .faceit
        .get_player_history(&identifier, limit)
        .await
        .map_err(|err| map_faceit_error(err, &identifier))?;

    Ok(ApiJson::ok(data).with_cache(&state.config.cache_control.json.faceit))
}

#[utoipa::path(
    get,
    path = "/v2/faceit/avatar/{identifier}",
    tag = "Public - FACEIT",
    params(FaceitLookupParam, FaceitAvatarQuery),
    responses(
        (status = 200, description = "FACEIT avatar metadata retrieved or raw image stream"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "FACEIT avatar not found"),
        (status = 422, description = "Invalid request parameters"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "FACEIT upstream failure"),
        (status = 503, description = "FACEIT service unavailable")
    )
)]
pub async fn get_public_faceit_avatar(
    api_key: RequireApiKey,
    State(state): State<AppState>,
    Path(param): Path<FaceitLookupParam>,
    Query(query): Query<FaceitAvatarQuery>,
) -> Result<Response, AppError> {
    api_key.require(&["faceit:avatar:read"])?;
    let base_url = state.config.app_url.trim_end_matches('/');
    let proxy_prefix = format!("{base_url}/v2/faceit/avatar");
    Box::pin(serve_avatar(&state, &param, &query, &proxy_prefix)).await
}

#[utoipa::path(
    get,
    path = "/server/faceit/player/{identifier}",
    tag = "Server - FACEIT",
    params(FaceitLookupParam),
    responses(
        (status = 200, description = "Compact FACEIT summary retrieved", body = ApiResponse<FaceitGameServerPlayerSummary>),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Invalid identifier"),
        (status = 502, description = "FACEIT upstream failure"),
        (status = 503, description = "FACEIT service unavailable")
    )
)]
pub async fn get_server_faceit_player(
    _server: RequireServerKey,
    State(state): State<AppState>,
    Path(param): Path<FaceitLookupParam>,
) -> Result<ApiJson<FaceitGameServerPlayerSummary>, AppError> {
    let identifier = validate_identifier(&param)?;
    let data = Box::pin(state.faceit.get_game_server_player_summary(&identifier))
        .await
        .map_err(|err| map_faceit_error(err, &identifier))?;

    Ok(ApiJson::ok(data))
}

#[utoipa::path(
    post,
    path = "/server/faceit/player/batch-lookup",
    tag = "Server - FACEIT",
    request_body = FaceitBatchLookupRequest,
    responses(
        (status = 200, description = "Batch FACEIT summaries retrieved", body = ApiResponse<BTreeMap<String, FaceitGameServerPlayerSummary>>),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Validation error"),
        (status = 502, description = "FACEIT upstream failure"),
        (status = 503, description = "FACEIT service unavailable")
    )
)]
pub async fn post_server_faceit_batch_lookup(
    _server: RequireServerKey,
    State(state): State<AppState>,
    Json(payload): Json<FaceitBatchLookupRequest>,
) -> Result<ApiJson<BTreeMap<String, FaceitGameServerPlayerSummary>>, AppError> {
    let normalized = FaceitBatchLookupRequest {
        steam_ids: payload
            .steam_ids
            .into_iter()
            .map(|id| id.trim().to_owned())
            .collect(),
    };
    normalized
        .validate()
        .map_err(|err| map_validation_errors(&err))?;

    let data = state
        .faceit
        .get_batch_game_server_summary(&normalized.steam_ids)
        .await
        .map_err(|err| map_faceit_error(err, "batch"))?;

    Ok(ApiJson::ok(data))
}

async fn serve_avatar(
    state: &AppState,
    param: &FaceitLookupParam,
    query: &FaceitAvatarQuery,
    proxy_prefix: &str,
) -> Result<Response, AppError> {
    query
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let raw_identifier = validate_identifier(param)?;

    let type_norm = query
        .asset_type
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase());
    let format_norm = query
        .format
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase());

    let mut is_json = format_norm.as_deref() == Some("json")
        || query
            .json
            .as_deref()
            .is_some_and(|v| !v.trim().is_empty() && v.trim() != "false" && v.trim() != "0");

    let clean_identifier = if raw_identifier.to_ascii_lowercase().ends_with(".json") {
        is_json = true;
        raw_identifier[..raw_identifier.len() - 5].trim().to_owned()
    } else {
        raw_identifier.clone()
    };

    if clean_identifier.is_empty() {
        return Err(AppError::Validation(vec![ApiFieldError {
            field: String::from("identifier"),
            message: String::from("Identifier must not be empty"),
            code: None,
        }]));
    }

    let avatar = Box::pin(
        state
            .faceit
            .get_avatar_data(&clean_identifier, proxy_prefix),
    )
    .await
    .map_err(|err| map_faceit_error(err, &raw_identifier))?;

    if is_json {
        return Ok(ApiJson::ok(FaceitAvatarResponse { avatar })
            .with_cache(&state.config.cache_control.json.faceit_avatar)
            .into_response());
    }

    let target_url = if type_norm.as_deref() == Some("cover") {
        avatar.cover_image
    } else {
        avatar.avatar
    };

    let Some(url) = target_url.filter(|u| !u.is_empty()) else {
        let asset_label = type_norm.as_deref().unwrap_or("avatar");
        return Err(AppError::NotFound(format!(
            "FACEIT {asset_label} image URL not found for identifier: {raw_identifier}"
        )));
    };

    proxy_image(
        &state.http,
        &url,
        &state.config.cache_control.media.faceit_avatar,
    )
    .await
}

fn map_faceit_error(err: FaceitServiceError, identifier: &str) -> AppError {
    match err {
        FaceitServiceError::NotFound => AppError::NotFound(format!(
            "FACEIT player not found for identifier: {identifier}"
        )),
        FaceitServiceError::RateLimited => {
            AppError::TooManyRequests(String::from("FACEIT upstream concurrency limit reached"))
        }
        FaceitServiceError::NotConfigured | FaceitServiceError::CircuitOpen => {
            AppError::ServiceUnavailable(String::from(
                "FACEIT lookup service is temporarily unavailable",
            ))
        }
        FaceitServiceError::UpstreamHttp(_) | FaceitServiceError::Transport => {
            AppError::BadGateway(String::from("FACEIT upstream request failed"))
        }
    }
}

fn validate_identifier(param: &FaceitLookupParam) -> Result<String, AppError> {
    let trimmed = param.identifier.trim().to_owned();
    let normalized = FaceitLookupParam {
        identifier: trimmed.clone(),
    };
    normalized
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    Ok(trimmed)
}

fn resolve_history_limit(state: &AppState, query: &FaceitHistoryQuery) -> Result<usize, AppError> {
    match query.limit {
        Some(val) => usize::try_from(val).map_err(|_| {
            AppError::Validation(vec![ApiFieldError {
                field: String::from("limit"),
                message: String::from("Invalid history limit"),
                code: None,
            }])
        }),
        None => Ok(state.config.faceit.history_default_limit),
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
