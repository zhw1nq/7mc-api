use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use garde::Validate;

use crate::features::steam::dto::{
    BasicSteamData, SteamAvatarQuery, SteamAvatarResponse, SteamLookupData, SteamLookupParam,
};
use crate::features::steam::service::SteamServiceError;
use crate::infra::state::AppState;
use crate::web::auth::{RequireApiKey, RequireJwt};
use crate::web::error::AppError;
use crate::web::response::{ApiFieldError, ApiJson, ApiResponse};

#[utoipa::path(
    get,
    path = "/internal/basic/steam/{identifier}",
    tag = "Internal Basic",
    params(SteamLookupParam),
    responses(
        (status = 200, description = "Basic Steam profile retrieved", body = ApiResponse<BasicSteamData>),
        (status = 404, description = "Steam user not found"),
        (status = 422, description = "Invalid identifier"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "Steam upstream failure"),
        (status = 503, description = "Steam service unavailable")
    )
)]
pub async fn get_basic_steam(
    State(state): State<AppState>,
    Path(param): Path<SteamLookupParam>,
) -> Result<ApiJson<BasicSteamData>, AppError> {
    let identifier = validate_identifier(&param)?;
    let data = state
        .steam
        .get_basic_steam(&identifier)
        .await
        .map_err(|err| map_steam_error(err, &identifier))?;

    Ok(ApiJson::ok(data))
}

#[utoipa::path(
    get,
    path = "/internal/steam/{identifier}",
    tag = "Internal - Steam",
    params(SteamLookupParam),
    responses(
        (status = 200, description = "Steam profile retrieved", body = ApiResponse<SteamLookupData>),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Steam user not found"),
        (status = 422, description = "Invalid identifier"),
        (status = 502, description = "Steam upstream failure"),
        (status = 503, description = "Steam service unavailable")
    )
)]
pub async fn get_internal_steam_profile(
    RequireJwt(_claims): RequireJwt,
    State(state): State<AppState>,
    Path(param): Path<SteamLookupParam>,
) -> Result<ApiJson<SteamLookupData>, AppError> {
    let identifier = validate_identifier(&param)?;
    let proxy_prefix = format!("{}/internal/steam/avatar", state.config.app_url);

    let data = Box::pin(state.steam.get_lookup_data(&identifier, &proxy_prefix))
        .await
        .map_err(|err| map_steam_error(err, &identifier))?;

    Ok(ApiJson::ok(data))
}

#[utoipa::path(
    get,
    path = "/internal/steam/avatar/{identifier}",
    tag = "Internal - Steam",
    params(SteamLookupParam, SteamAvatarQuery),
    responses(
        (status = 200, description = "Steam avatar metadata retrieved or raw image stream"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Steam avatar not found"),
        (status = 422, description = "Invalid request parameters"),
        (status = 502, description = "Steam upstream failure"),
        (status = 503, description = "Steam service unavailable")
    )
)]
pub async fn get_internal_steam_avatar(
    RequireJwt(_claims): RequireJwt,
    State(state): State<AppState>,
    Path(param): Path<SteamLookupParam>,
    Query(query): Query<SteamAvatarQuery>,
) -> Result<Response, AppError> {
    let proxy_prefix = format!("{}/internal/steam/avatar", state.config.app_url);
    serve_avatar(&state, &param, &query, &proxy_prefix).await
}

#[utoipa::path(
    get,
    path = "/v2/steam/{identifier}",
    tag = "Public - Steam",
    params(SteamLookupParam),
    responses(
        (status = 200, description = "Steam profile retrieved", body = ApiResponse<SteamLookupData>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Steam user not found"),
        (status = 422, description = "Invalid identifier"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "Steam upstream failure"),
        (status = 503, description = "Steam service unavailable")
    )
)]
pub async fn get_public_steam_profile(
    api_key: RequireApiKey,
    State(state): State<AppState>,
    Path(param): Path<SteamLookupParam>,
) -> Result<ApiJson<SteamLookupData>, AppError> {
    api_key.require(&["steam:profile:read"])?;
    let identifier = validate_identifier(&param)?;
    let proxy_prefix = format!("{}/v2/steam/avatar", state.config.app_url);

    let data = Box::pin(state.steam.get_lookup_data(&identifier, &proxy_prefix))
        .await
        .map_err(|err| map_steam_error(err, &identifier))?;

    Ok(ApiJson::ok(data))
}

#[utoipa::path(
    get,
    path = "/v2/steam/avatar/{identifier}",
    tag = "Public - Steam",
    params(SteamLookupParam, SteamAvatarQuery),
    responses(
        (status = 200, description = "Steam avatar metadata retrieved or raw image stream"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Steam avatar not found"),
        (status = 422, description = "Invalid request parameters"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "Steam upstream failure"),
        (status = 503, description = "Steam service unavailable")
    )
)]
pub async fn get_public_steam_avatar(
    api_key: RequireApiKey,
    State(state): State<AppState>,
    Path(param): Path<SteamLookupParam>,
    Query(query): Query<SteamAvatarQuery>,
) -> Result<Response, AppError> {
    api_key.require(&["steam:avatar:read"])?;
    let proxy_prefix = format!("{}/v2/steam/avatar", state.config.app_url);
    serve_avatar(&state, &param, &query, &proxy_prefix).await
}

async fn serve_avatar(
    state: &AppState,
    param: &SteamLookupParam,
    query: &SteamAvatarQuery,
    proxy_prefix: &str,
) -> Result<Response, AppError> {
    validate_query(query)?;
    let raw_identifier = validate_identifier(param)?;

    let size_norm = query.size.as_deref().map(|s| s.trim().to_ascii_lowercase());
    let format_norm = query
        .format
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase());

    let mut is_json = format_norm.as_deref() == Some("json")
        || size_norm.as_deref() == Some("json")
        || query
            .json
            .as_deref()
            .is_some_and(|v| !v.trim().is_empty() && v.trim() != "false" && v.trim() != "0");

    let clean_identifier = if raw_identifier.to_ascii_lowercase().ends_with(".json") {
        is_json = true;
        raw_identifier[..raw_identifier.len() - 5].to_owned()
    } else {
        raw_identifier.clone()
    };

    let avatar = state
        .steam
        .get_avatar_data(&clean_identifier, proxy_prefix)
        .await
        .map_err(|err| map_steam_error(err, &raw_identifier))?;

    if is_json {
        return Ok(ApiJson::ok(SteamAvatarResponse { avatar }).into_response());
    }

    let target_url = match size_norm.as_deref() {
        Some("medium") => avatar.medium_url,
        Some("small") => avatar.small_url,
        _ => avatar.url,
    };

    if target_url.is_empty() {
        return Err(AppError::NotFound(format!(
            "Steam avatar not found for identifier: {raw_identifier}"
        )));
    }

    proxy_image(&state.http, &target_url).await
}

pub(crate) async fn proxy_image(http: &reqwest::Client, url: &str) -> Result<Response, AppError> {
    let upstream_res =
        http.get(url).send().await.map_err(|_| {
            AppError::BadGateway(String::from("Failed to fetch image from upstream"))
        })?;

    if !upstream_res.status().is_success() {
        return Err(AppError::BadGateway(format!(
            "Upstream image host returned status {}",
            upstream_res.status()
        )));
    }

    let mut response_builder = Response::builder().header(
        CACHE_CONTROL,
        "public, max-age=86400, s-maxage=86400, stale-while-revalidate=3600",
    );

    if let Some(content_type) = upstream_res.headers().get(CONTENT_TYPE) {
        response_builder = response_builder.header(CONTENT_TYPE, content_type);
    } else {
        response_builder = response_builder.header(CONTENT_TYPE, "image/jpeg");
    }

    if let Some(content_length) = upstream_res.headers().get(CONTENT_LENGTH) {
        response_builder = response_builder.header(CONTENT_LENGTH, content_length);
    }

    let bytes = upstream_res
        .bytes()
        .await
        .map_err(|_| AppError::BadGateway(String::from("Failed to read upstream image data")))?;

    response_builder
        .body(Body::from(bytes))
        .map_err(|err| AppError::Internal(anyhow::anyhow!(err)))
}

fn map_steam_error(err: SteamServiceError, identifier: &str) -> AppError {
    match err {
        SteamServiceError::NotFound => {
            AppError::NotFound(format!("Steam user not found for identifier: {identifier}"))
        }
        SteamServiceError::RateLimited => {
            AppError::TooManyRequests(String::from("Steam upstream concurrency limit reached"))
        }
        SteamServiceError::NotConfigured | SteamServiceError::CircuitOpen => {
            AppError::ServiceUnavailable(String::from(
                "Steam lookup service is temporarily unavailable",
            ))
        }
        SteamServiceError::UpstreamHttp(_) | SteamServiceError::Transport => {
            AppError::BadGateway(String::from("Steam upstream request failed"))
        }
    }
}

fn validate_identifier(param: &SteamLookupParam) -> Result<String, AppError> {
    let trimmed = param.identifier.trim().to_owned();
    let normalized = SteamLookupParam {
        identifier: trimmed.clone(),
    };
    normalized
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    Ok(trimmed)
}

fn validate_query(query: &SteamAvatarQuery) -> Result<(), AppError> {
    query.validate().map_err(|err| map_validation_errors(&err))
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
