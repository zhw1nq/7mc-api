use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;

use crate::features::player_sync::dto::{
    AvatarTarget, AvatarTargetParam, ServerPlayerResponse, SteamIdParam, parse_avatar_target,
    validate_steam_id64,
};
use crate::features::player_sync::image_norm::{AVATAR_HEIGHT, AVATAR_WIDTH, NormalizedAvatar};
use crate::infra::state::AppState;
use crate::web::auth::RequireServerKey;
use crate::web::error::AppError;
use crate::web::response::{ApiFieldError, ApiJson, ApiResponse};

#[utoipa::path(
    get,
    path = "/server/players/{steamId64}",
    tag = "Server - Players",
    params(SteamIdParam),
    responses(
        (status = 200, description = "Server player sync lookup resolved", body = ApiResponse<ServerPlayerResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Invalid steamId64"),
        (status = 500, description = "Database error")
    )
)]
pub async fn get_server_player(
    _server: RequireServerKey,
    State(state): State<AppState>,
    Path(param): Path<SteamIdParam>,
) -> Result<ApiJson<ServerPlayerResponse>, AppError> {
    let steam_id64 = validate_steam_id64(&param.steam_id64)
        .map_err(|msg| single_field_error("steamId64", msg))?;
    let base_url = state.config.app_url.trim_end_matches('/');
    let data = state
        .player_sync
        .get_player_sync(&steam_id64, base_url)
        .await?;
    Ok(ApiJson::ok(data))
}

#[utoipa::path(
    get,
    path = "/server/players/avatar/{target}",
    tag = "Server - Players",
    params(AvatarTargetParam),
    responses(
        (status = 200, description = "64x64 8-bit RGB PNG avatar or fallback slot image"),
        (status = 304, description = "Avatar cached via ETag"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Registered player not found for steamId64"),
        (status = 422, description = "Invalid avatar slot or steamId64"),
        (status = 500, description = "Database error")
    )
)]
pub async fn get_server_player_avatar(
    _server: RequireServerKey,
    State(state): State<AppState>,
    Path(param): Path<AvatarTargetParam>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let target =
        parse_avatar_target(&param.target).map_err(|msg| single_field_error("target", msg))?;
    let avatar = match target {
        AvatarTarget::FallbackSlot(slot) => state
            .player_sync
            .get_fallback_avatar(slot)
            .ok_or_else(|| AppError::NotFound(String::from("Fallback avatar not found")))?,
        AvatarTarget::SteamId64(steam_id64) => state
            .player_sync
            .get_player_avatar(&steam_id64)
            .await?
            .ok_or_else(|| AppError::NotFound(String::from("Player not found")))?,
    };

    build_png_response(&state, &headers, &avatar)
}

fn build_png_response(
    state: &AppState,
    req_headers: &HeaderMap,
    avatar: &NormalizedAvatar,
) -> Result<Response, AppError> {
    let base_cache = state
        .config
        .cache_control
        .media
        .player_avatar
        .header_value();
    let cache_header = if state.config.cache_control.media.player_avatar.enabled {
        format!("{base_cache}, immutable")
    } else {
        base_cache
    };
    let etag_value = format!("\"{}\"", avatar.sha256);

    if let Some(if_none_match) = req_headers.get(IF_NONE_MATCH).and_then(|v| v.to_str().ok())
        && if_none_match.split(',').any(|tag| tag.trim() == etag_value)
    {
        return Response::builder()
            .status(StatusCode::NOT_MODIFIED)
            .header(CACHE_CONTROL, &cache_header)
            .header(ETAG, &etag_value)
            .body(Body::empty())
            .map_err(|err| AppError::Internal(anyhow::anyhow!(err)));
    }

    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, HeaderValue::from_static("image/png"))
        .header(CONTENT_LENGTH, avatar.bytes.len().to_string())
        .header(CACHE_CONTROL, cache_header)
        .header(ETAG, etag_value)
        .header("x-avatar-source", avatar.source)
        .header("x-image-width", AVATAR_WIDTH.to_string())
        .header("x-image-height", AVATAR_HEIGHT.to_string())
        .header("x-image-color", HeaderValue::from_static("rgb8"));

    builder = builder.header("x-image-sha256", &avatar.sha256);

    builder
        .body(Body::from(avatar.bytes.to_vec()))
        .map_err(|err| AppError::Internal(anyhow::anyhow!(err)))
}

fn single_field_error(field: &str, message: String) -> AppError {
    AppError::Validation(vec![ApiFieldError {
        field: field.to_owned(),
        message,
        code: None,
    }])
}
