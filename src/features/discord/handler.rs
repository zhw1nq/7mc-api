use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Response};
use garde::Validate;

use crate::features::discord::dto::{
    BasicDiscordData, DiscordAvatarQuery, DiscordAvatarResponse, DiscordGatewayStatus,
    DiscordLookupParam, DiscordLookupResult,
};
use crate::features::discord::service::DiscordServiceError;
use crate::infra::state::AppState;
use crate::web::auth::{RequireAdmin, RequireApiKey, RequireJwt};
use crate::web::error::AppError;
use crate::web::permissions::{
    API_DISCORD_AVATAR_READ, API_DISCORD_PROFILE_READ, WEB_ADMIN_DISCORD_GATEWAY_READ,
};
use crate::web::proxy::proxy_image;
use crate::web::response::{ApiFieldError, ApiJson, ApiResponse};

#[utoipa::path(
    get,
    path = "/internal/basic/discord/{identifier}",
    tag = "Internal Basic",
    params(DiscordLookupParam),
    responses(
        (status = 200, description = "Basic Discord profile retrieved", body = ApiResponse<BasicDiscordData>),
        (status = 404, description = "Discord user not found"),
        (status = 422, description = "Invalid identifier"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "Discord upstream failure"),
        (status = 503, description = "Discord service unavailable")
    )
)]
pub async fn get_basic_discord(
    State(state): State<AppState>,
    Path(param): Path<DiscordLookupParam>,
) -> Result<ApiJson<BasicDiscordData>, AppError> {
    let identifier = validate_identifier(&param)?;
    let data = state
        .discord
        .get_basic_discord(&identifier)
        .await
        .map_err(|err| map_discord_error(err, &identifier))?;

    Ok(ApiJson::ok(data).with_cache(&state.config.cache_control.json.basic_discord))
}

#[utoipa::path(
    get,
    path = "/internal/discord/gateway/status",
    tag = "Internal - Discord",
    responses(
        (status = 200, description = "Discord Gateway status retrieved", body = ApiResponse<DiscordGatewayStatus>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden")
    )
)]
pub async fn get_discord_gateway_status(
    admin: RequireAdmin,
    State(state): State<AppState>,
) -> Result<ApiJson<DiscordGatewayStatus>, AppError> {
    admin.require(&[WEB_ADMIN_DISCORD_GATEWAY_READ])?;
    Ok(ApiJson::ok(state.discord.get_gateway_status().await))
}

#[utoipa::path(
    get,
    path = "/internal/discord/{identifier}",
    tag = "Internal - Discord",
    params(DiscordLookupParam),
    responses(
        (status = 200, description = "Discord profile retrieved", body = ApiResponse<DiscordLookupResult>),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Discord user not found"),
        (status = 422, description = "Invalid identifier"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "Discord upstream failure"),
        (status = 503, description = "Discord service unavailable")
    )
)]
pub async fn get_internal_discord_profile(
    RequireJwt(_claims): RequireJwt,
    State(state): State<AppState>,
    Path(param): Path<DiscordLookupParam>,
) -> Result<ApiJson<DiscordLookupResult>, AppError> {
    let identifier = validate_identifier(&param)?;
    let base_url = state.config.app_url.trim_end_matches('/');
    let proxy_prefix = format!("{base_url}/internal/discord/avatar");

    let data = Box::pin(state.discord.get_lookup_data(&identifier, &proxy_prefix))
        .await
        .map_err(|err| map_discord_error(err, &identifier))?;

    Ok(ApiJson::ok(data).with_cache(&state.config.cache_control.json.discord))
}

#[utoipa::path(
    get,
    path = "/internal/discord/avatar/{identifier}",
    tag = "Internal - Discord",
    params(DiscordLookupParam, DiscordAvatarQuery),
    responses(
        (status = 200, description = "Discord avatar metadata retrieved or raw image stream"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Discord avatar not found"),
        (status = 422, description = "Invalid request parameters"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "Discord upstream failure"),
        (status = 503, description = "Discord service unavailable")
    )
)]
pub async fn get_internal_discord_avatar(
    RequireJwt(_claims): RequireJwt,
    State(state): State<AppState>,
    Path(param): Path<DiscordLookupParam>,
    Query(query): Query<DiscordAvatarQuery>,
) -> Result<Response, AppError> {
    let base_url = state.config.app_url.trim_end_matches('/');
    let proxy_prefix = format!("{base_url}/internal/discord/avatar");
    serve_avatar(&state, &param, &query, &proxy_prefix).await
}

#[utoipa::path(
    get,
    path = "/v2/discord/{identifier}",
    tag = "Public - Discord",
    params(DiscordLookupParam),
    responses(
        (status = 200, description = "Discord profile retrieved", body = ApiResponse<DiscordLookupResult>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Discord user not found"),
        (status = 422, description = "Invalid identifier"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "Discord upstream failure"),
        (status = 503, description = "Discord service unavailable")
    )
)]
pub async fn get_public_discord_profile(
    api_key: RequireApiKey,
    State(state): State<AppState>,
    Path(param): Path<DiscordLookupParam>,
) -> Result<ApiJson<DiscordLookupResult>, AppError> {
    api_key.require(&[API_DISCORD_PROFILE_READ])?;
    let identifier = validate_identifier(&param)?;
    let base_url = state.config.app_url.trim_end_matches('/');
    let proxy_prefix = format!("{base_url}/v2/discord/avatar");

    let data = Box::pin(state.discord.get_lookup_data(&identifier, &proxy_prefix))
        .await
        .map_err(|err| map_discord_error(err, &identifier))?;

    Ok(ApiJson::ok(data).with_cache(&state.config.cache_control.json.discord))
}

#[utoipa::path(
    get,
    path = "/v2/discord/avatar/{identifier}",
    tag = "Public - Discord",
    params(DiscordLookupParam, DiscordAvatarQuery),
    responses(
        (status = 200, description = "Discord avatar metadata retrieved or raw image stream"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Discord avatar not found"),
        (status = 422, description = "Invalid request parameters"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 502, description = "Discord upstream failure"),
        (status = 503, description = "Discord service unavailable")
    )
)]
pub async fn get_public_discord_avatar(
    api_key: RequireApiKey,
    State(state): State<AppState>,
    Path(param): Path<DiscordLookupParam>,
    Query(query): Query<DiscordAvatarQuery>,
) -> Result<Response, AppError> {
    api_key.require(&[API_DISCORD_AVATAR_READ])?;
    let base_url = state.config.app_url.trim_end_matches('/');
    let proxy_prefix = format!("{base_url}/v2/discord/avatar");
    serve_avatar(&state, &param, &query, &proxy_prefix).await
}

async fn serve_avatar(
    state: &AppState,
    param: &DiscordLookupParam,
    query: &DiscordAvatarQuery,
    proxy_prefix: &str,
) -> Result<Response, AppError> {
    validate_query(query)?;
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
            .discord
            .get_avatar_data(&clean_identifier, proxy_prefix),
    )
    .await
    .map_err(|err| map_discord_error(err, &raw_identifier))?;

    if is_json {
        return Ok(ApiJson::ok(DiscordAvatarResponse { avatar })
            .with_cache(&state.config.cache_control.json.discord_avatar)
            .into_response());
    }

    let target_url = if type_norm.as_deref() == Some("banner") {
        avatar.banner.url
    } else {
        Some(avatar.url)
    };

    let Some(url) = target_url.filter(|u| !u.is_empty()) else {
        let asset_label = type_norm.as_deref().unwrap_or("avatar");
        return Err(AppError::NotFound(format!(
            "Discord {asset_label} image URL not found for identifier: {raw_identifier}"
        )));
    };

    proxy_image(
        &state.proxy_http,
        &url,
        &state.config.cache_control.media.discord_avatar,
    )
    .await
}

fn map_discord_error(err: DiscordServiceError, identifier: &str) -> AppError {
    match err {
        DiscordServiceError::NotFound => AppError::NotFound(format!(
            "Discord user not found for identifier: {identifier}"
        )),
        DiscordServiceError::RateLimited => {
            AppError::TooManyRequests(String::from("Discord upstream concurrency limit reached"))
        }
        DiscordServiceError::NotConfigured | DiscordServiceError::CircuitOpen => {
            AppError::ServiceUnavailable(String::from(
                "Discord lookup service is temporarily unavailable",
            ))
        }
        DiscordServiceError::UpstreamHttp(_) | DiscordServiceError::Transport => {
            AppError::BadGateway(String::from("Discord upstream request failed"))
        }
    }
}

fn validate_identifier(param: &DiscordLookupParam) -> Result<String, AppError> {
    let trimmed = param.identifier.trim().to_owned();
    let normalized = DiscordLookupParam {
        identifier: trimmed.clone(),
    };
    normalized
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    Ok(trimmed)
}

fn validate_query(query: &DiscordAvatarQuery) -> Result<(), AppError> {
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
