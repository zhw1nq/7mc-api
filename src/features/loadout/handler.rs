use axum::extract::State;
use axum::http::{HeaderMap, header};
use garde::Validate;

use crate::features::loadout::dto::{
    AgentPatchesCategoryResponse, AgentsCategoryResponse, GlovesCategoryResponse,
    GraffitiCategoryResponse, KnivesCategoryResponse, MusicKitCategoryResponse,
    PinCategoryResponse, RevisionResponse, StatTrakBatchRequest, StatTrakBatchResponse,
    SteamIdParam, TeamDefindexParam, TeamParam, TeamSlotParam, UpsertAgentPatchRequest,
    UpsertAgentRequest, UpsertGloveRequest, UpsertGraffitiRequest, UpsertKnifeRequest,
    UpsertMusicKitRequest, UpsertPinRequest, UpsertWeaponSkinRequest, WeaponFilterQuery,
    WeaponSkinsCategoryResponse,
};
use crate::features::loadout::model::LoadoutTeam;
use crate::features::loadout::service::LoadoutServiceError;
use crate::features::steam::steam_id::is_steam_id64;
use crate::infra::state::AppState;
use crate::web::auth::{RequireJwt, RequireServerKey};
use crate::web::error::AppError;
use crate::web::extractors::{AppPath, AppQuery, AppValid};
use crate::web::response::{ApiFieldError, ApiJson, ApiResponse};

#[utoipa::path(
    get,
    path = "/internal/loadout/weapons",
    tag = "Internal - Loadout",
    params(WeaponFilterQuery),
    responses(
        (status = 200, description = "Weapon skins retrieved", body = ApiResponse<WeaponSkinsCategoryResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn get_internal_weapons(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppQuery(query): AppQuery<WeaponFilterQuery>,
) -> Result<ApiJson<WeaponSkinsCategoryResponse>, AppError> {
    validate_params(&query)?;
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let data = state
        .loadout
        .get_weapons(&steam_id64, Some(&query))
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(data.revision);
    Ok(ApiJson::ok(data).with_etag(etag))
}

#[utoipa::path(
    put,
    path = "/internal/loadout/weapons/{team}/{defindex}",
    tag = "Internal - Loadout",
    params(TeamDefindexParam),
    request_body = UpsertWeaponSkinRequest,
    responses(
        (status = 200, description = "Weapon skin saved", body = ApiResponse<RevisionResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 409, description = "Revision mismatch"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn put_internal_weapon(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<TeamDefindexParam>,
    AppValid(body): AppValid<UpsertWeaponSkinRequest>,
) -> Result<ApiJson<RevisionResponse>, AppError> {
    validate_params(&param)?;
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let team = parse_team(&param.team)?;
    let expected = parse_if_match(&headers)?;
    let resp = state
        .loadout
        .upsert_weapon(&steam_id64, team, param.defindex, &body, expected)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(resp.revision);
    Ok(ApiJson::ok(resp).with_etag(etag))
}

#[utoipa::path(
    delete,
    path = "/internal/loadout/weapons/{team}/{defindex}",
    tag = "Internal - Loadout",
    params(TeamDefindexParam),
    responses(
        (status = 200, description = "Weapon skin removed", body = ApiResponse<RevisionResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 409, description = "Revision mismatch"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn delete_internal_weapon(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<TeamDefindexParam>,
) -> Result<ApiJson<RevisionResponse>, AppError> {
    validate_params(&param)?;
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let team = parse_team(&param.team)?;
    let expected = parse_if_match(&headers)?;
    let resp = state
        .loadout
        .delete_weapon(&steam_id64, team, param.defindex, expected)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(resp.revision);
    Ok(ApiJson::ok(resp).with_etag(etag))
}

#[utoipa::path(
    post,
    path = "/internal/loadout/weapons/{team}/{defindex}/stattrak/reset",
    tag = "Internal - Loadout",
    params(TeamDefindexParam),
    responses(
        (status = 200, description = "Weapon StatTrak reset", body = ApiResponse<RevisionResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 409, description = "Revision mismatch")
    )
)]
pub async fn post_internal_weapon_stattrak_reset(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<TeamDefindexParam>,
) -> Result<ApiJson<RevisionResponse>, AppError> {
    validate_params(&param)?;
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let team = parse_team(&param.team)?;
    let expected = parse_if_match(&headers)?;
    let resp = state
        .loadout
        .reset_weapon_stattrak(&steam_id64, team, param.defindex, expected)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(resp.revision);
    Ok(ApiJson::ok(resp).with_etag(etag))
}

#[utoipa::path(
    get,
    path = "/internal/loadout/knives",
    tag = "Internal - Loadout",
    responses(
        (status = 200, description = "Knives retrieved", body = ApiResponse<KnivesCategoryResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked")
    )
)]
pub async fn get_internal_knives(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<ApiJson<KnivesCategoryResponse>, AppError> {
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let data = state
        .loadout
        .get_knives(&steam_id64, false)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(data.revision);
    Ok(ApiJson::ok(data).with_etag(etag))
}

#[utoipa::path(
    put,
    path = "/internal/loadout/knives/{team}",
    tag = "Internal - Loadout",
    params(TeamParam),
    request_body = UpsertKnifeRequest,
    responses(
        (status = 200, description = "Knife saved", body = ApiResponse<RevisionResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 409, description = "Revision mismatch"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn put_internal_knife(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<TeamParam>,
    AppValid(body): AppValid<UpsertKnifeRequest>,
) -> Result<ApiJson<RevisionResponse>, AppError> {
    validate_params(&param)?;
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let team = parse_team(&param.team)?;
    let expected = parse_if_match(&headers)?;
    let resp = state
        .loadout
        .upsert_knife(&steam_id64, team, &body, expected)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(resp.revision);
    Ok(ApiJson::ok(resp).with_etag(etag))
}

#[utoipa::path(
    delete,
    path = "/internal/loadout/knives/{team}",
    tag = "Internal - Loadout",
    params(TeamParam),
    responses(
        (status = 200, description = "Knife deactivated", body = ApiResponse<RevisionResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 409, description = "Revision mismatch")
    )
)]
pub async fn delete_internal_knife(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<TeamParam>,
) -> Result<ApiJson<RevisionResponse>, AppError> {
    validate_params(&param)?;
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let team = parse_team(&param.team)?;
    let expected = parse_if_match(&headers)?;
    let resp = state
        .loadout
        .deactivate_knife(&steam_id64, team, expected)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(resp.revision);
    Ok(ApiJson::ok(resp).with_etag(etag))
}

#[utoipa::path(
    post,
    path = "/internal/loadout/knives/{team}/{defindex}/stattrak/reset",
    tag = "Internal - Loadout",
    params(TeamDefindexParam),
    responses(
        (status = 200, description = "Knife StatTrak reset", body = ApiResponse<RevisionResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 409, description = "Revision mismatch")
    )
)]
pub async fn post_internal_knife_stattrak_reset(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<TeamDefindexParam>,
) -> Result<ApiJson<RevisionResponse>, AppError> {
    validate_params(&param)?;
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let team = parse_team(&param.team)?;
    let expected = parse_if_match(&headers)?;
    let resp = state
        .loadout
        .reset_knife_stattrak(&steam_id64, team, param.defindex, expected)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(resp.revision);
    Ok(ApiJson::ok(resp).with_etag(etag))
}

#[utoipa::path(
    get,
    path = "/internal/loadout/gloves",
    tag = "Internal - Loadout",
    responses(
        (status = 200, description = "Gloves retrieved", body = ApiResponse<GlovesCategoryResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked")
    )
)]
pub async fn get_internal_gloves(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<ApiJson<GlovesCategoryResponse>, AppError> {
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let data = state
        .loadout
        .get_gloves(&steam_id64, false)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(data.revision);
    Ok(ApiJson::ok(data).with_etag(etag))
}

#[utoipa::path(
    put,
    path = "/internal/loadout/gloves/{team}",
    tag = "Internal - Loadout",
    params(TeamParam),
    request_body = UpsertGloveRequest,
    responses(
        (status = 200, description = "Glove saved", body = ApiResponse<RevisionResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 409, description = "Revision mismatch"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn put_internal_glove(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<TeamParam>,
    AppValid(body): AppValid<UpsertGloveRequest>,
) -> Result<ApiJson<RevisionResponse>, AppError> {
    validate_params(&param)?;
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let team = parse_team(&param.team)?;
    let expected = parse_if_match(&headers)?;
    let resp = state
        .loadout
        .upsert_glove(&steam_id64, team, &body, expected)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(resp.revision);
    Ok(ApiJson::ok(resp).with_etag(etag))
}

#[utoipa::path(
    delete,
    path = "/internal/loadout/gloves/{team}",
    tag = "Internal - Loadout",
    params(TeamParam),
    responses(
        (status = 200, description = "Glove deactivated", body = ApiResponse<RevisionResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 409, description = "Revision mismatch")
    )
)]
pub async fn delete_internal_glove(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<TeamParam>,
) -> Result<ApiJson<RevisionResponse>, AppError> {
    validate_params(&param)?;
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let team = parse_team(&param.team)?;
    let expected = parse_if_match(&headers)?;
    let resp = state
        .loadout
        .deactivate_glove(&steam_id64, team, expected)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(resp.revision);
    Ok(ApiJson::ok(resp).with_etag(etag))
}

#[utoipa::path(
    get,
    path = "/internal/loadout/agents",
    tag = "Internal - Loadout",
    responses(
        (status = 200, description = "Agents retrieved", body = ApiResponse<AgentsCategoryResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked")
    )
)]
pub async fn get_internal_agents(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<ApiJson<AgentsCategoryResponse>, AppError> {
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let data = state
        .loadout
        .get_agents(&steam_id64)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(data.revision);
    Ok(ApiJson::ok(data).with_etag(etag))
}

#[utoipa::path(
    put,
    path = "/internal/loadout/agents/{team}",
    tag = "Internal - Loadout",
    params(TeamParam),
    request_body = UpsertAgentRequest,
    responses(
        (status = 200, description = "Agent saved", body = ApiResponse<RevisionResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 409, description = "Revision mismatch"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn put_internal_agent(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<TeamParam>,
    AppValid(body): AppValid<UpsertAgentRequest>,
) -> Result<ApiJson<RevisionResponse>, AppError> {
    validate_params(&param)?;
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let team = parse_team(&param.team)?;
    let expected = parse_if_match(&headers)?;
    let resp = state
        .loadout
        .upsert_agent(&steam_id64, team, &body, expected)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(resp.revision);
    Ok(ApiJson::ok(resp).with_etag(etag))
}

#[utoipa::path(
    delete,
    path = "/internal/loadout/agents/{team}",
    tag = "Internal - Loadout",
    params(TeamParam),
    responses(
        (status = 200, description = "Agent removed", body = ApiResponse<RevisionResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 409, description = "Revision mismatch")
    )
)]
pub async fn delete_internal_agent(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<TeamParam>,
) -> Result<ApiJson<RevisionResponse>, AppError> {
    validate_params(&param)?;
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let team = parse_team(&param.team)?;
    let expected = parse_if_match(&headers)?;
    let resp = state
        .loadout
        .delete_agent(&steam_id64, team, expected)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(resp.revision);
    Ok(ApiJson::ok(resp).with_etag(etag))
}

#[utoipa::path(
    get,
    path = "/internal/loadout/agent-patches",
    tag = "Internal - Loadout",
    responses(
        (status = 200, description = "Agent patches retrieved", body = ApiResponse<AgentPatchesCategoryResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked")
    )
)]
pub async fn get_internal_agent_patches(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<ApiJson<AgentPatchesCategoryResponse>, AppError> {
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let data = state
        .loadout
        .get_agent_patches(&steam_id64)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(data.revision);
    Ok(ApiJson::ok(data).with_etag(etag))
}

#[utoipa::path(
    put,
    path = "/internal/loadout/agent-patches/{team}/{slot}",
    tag = "Internal - Loadout",
    params(TeamSlotParam),
    request_body = UpsertAgentPatchRequest,
    responses(
        (status = 200, description = "Agent patch saved", body = ApiResponse<RevisionResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 409, description = "Revision mismatch"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn put_internal_agent_patch(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<TeamSlotParam>,
    AppValid(body): AppValid<UpsertAgentPatchRequest>,
) -> Result<ApiJson<RevisionResponse>, AppError> {
    validate_params(&param)?;
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let team = parse_team(&param.team)?;
    let expected = parse_if_match(&headers)?;
    let resp = state
        .loadout
        .upsert_agent_patch(&steam_id64, team, param.slot, &body, expected)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(resp.revision);
    Ok(ApiJson::ok(resp).with_etag(etag))
}

#[utoipa::path(
    delete,
    path = "/internal/loadout/agent-patches/{team}/{slot}",
    tag = "Internal - Loadout",
    params(TeamSlotParam),
    responses(
        (status = 200, description = "Agent patch removed", body = ApiResponse<RevisionResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 409, description = "Revision mismatch")
    )
)]
pub async fn delete_internal_agent_patch(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<TeamSlotParam>,
) -> Result<ApiJson<RevisionResponse>, AppError> {
    validate_params(&param)?;
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let team = parse_team(&param.team)?;
    let expected = parse_if_match(&headers)?;
    let resp = state
        .loadout
        .delete_agent_patch(&steam_id64, team, param.slot, expected)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(resp.revision);
    Ok(ApiJson::ok(resp).with_etag(etag))
}

#[utoipa::path(
    get,
    path = "/internal/loadout/music-kit",
    tag = "Internal - Loadout",
    responses(
        (status = 200, description = "Music kit retrieved", body = ApiResponse<MusicKitCategoryResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked")
    )
)]
pub async fn get_internal_music_kit(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<ApiJson<MusicKitCategoryResponse>, AppError> {
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let data = state
        .loadout
        .get_music_kit(&steam_id64)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(data.revision);
    Ok(ApiJson::ok(data).with_etag(etag))
}

#[utoipa::path(
    put,
    path = "/internal/loadout/music-kit",
    tag = "Internal - Loadout",
    request_body = UpsertMusicKitRequest,
    responses(
        (status = 200, description = "Music kit saved", body = ApiResponse<RevisionResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 409, description = "Revision mismatch"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn put_internal_music_kit(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppValid(body): AppValid<UpsertMusicKitRequest>,
) -> Result<ApiJson<RevisionResponse>, AppError> {
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let expected = parse_if_match(&headers)?;
    let resp = state
        .loadout
        .upsert_music_kit(&steam_id64, &body, expected)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(resp.revision);
    Ok(ApiJson::ok(resp).with_etag(etag))
}

#[utoipa::path(
    delete,
    path = "/internal/loadout/music-kit",
    tag = "Internal - Loadout",
    responses(
        (status = 200, description = "Music kit removed", body = ApiResponse<RevisionResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 409, description = "Revision mismatch")
    )
)]
pub async fn delete_internal_music_kit(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<ApiJson<RevisionResponse>, AppError> {
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let expected = parse_if_match(&headers)?;
    let resp = state
        .loadout
        .delete_music_kit(&steam_id64, expected)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(resp.revision);
    Ok(ApiJson::ok(resp).with_etag(etag))
}

#[utoipa::path(
    get,
    path = "/internal/loadout/pin",
    tag = "Internal - Loadout",
    responses(
        (status = 200, description = "Pin retrieved", body = ApiResponse<PinCategoryResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked")
    )
)]
pub async fn get_internal_pin(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<ApiJson<PinCategoryResponse>, AppError> {
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let data = state
        .loadout
        .get_pin(&steam_id64)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(data.revision);
    Ok(ApiJson::ok(data).with_etag(etag))
}

#[utoipa::path(
    put,
    path = "/internal/loadout/pin",
    tag = "Internal - Loadout",
    request_body = UpsertPinRequest,
    responses(
        (status = 200, description = "Pin saved", body = ApiResponse<RevisionResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 409, description = "Revision mismatch"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn put_internal_pin(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppValid(body): AppValid<UpsertPinRequest>,
) -> Result<ApiJson<RevisionResponse>, AppError> {
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let expected = parse_if_match(&headers)?;
    let resp = state
        .loadout
        .upsert_pin(&steam_id64, &body, expected)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(resp.revision);
    Ok(ApiJson::ok(resp).with_etag(etag))
}

#[utoipa::path(
    delete,
    path = "/internal/loadout/pin",
    tag = "Internal - Loadout",
    responses(
        (status = 200, description = "Pin removed", body = ApiResponse<RevisionResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 409, description = "Revision mismatch")
    )
)]
pub async fn delete_internal_pin(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<ApiJson<RevisionResponse>, AppError> {
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let expected = parse_if_match(&headers)?;
    let resp = state
        .loadout
        .delete_pin(&steam_id64, expected)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(resp.revision);
    Ok(ApiJson::ok(resp).with_etag(etag))
}

#[utoipa::path(
    get,
    path = "/internal/loadout/graffiti",
    tag = "Internal - Loadout",
    responses(
        (status = 200, description = "Graffiti retrieved", body = ApiResponse<GraffitiCategoryResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked")
    )
)]
pub async fn get_internal_graffiti(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<ApiJson<GraffitiCategoryResponse>, AppError> {
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let data = state
        .loadout
        .get_graffiti(&steam_id64)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(data.revision);
    Ok(ApiJson::ok(data).with_etag(etag))
}

#[utoipa::path(
    put,
    path = "/internal/loadout/graffiti",
    tag = "Internal - Loadout",
    request_body = UpsertGraffitiRequest,
    responses(
        (status = 200, description = "Graffiti saved", body = ApiResponse<RevisionResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 409, description = "Revision mismatch"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn put_internal_graffiti(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppValid(body): AppValid<UpsertGraffitiRequest>,
) -> Result<ApiJson<RevisionResponse>, AppError> {
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let expected = parse_if_match(&headers)?;
    let resp = state
        .loadout
        .upsert_graffiti(&steam_id64, &body, expected)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(resp.revision);
    Ok(ApiJson::ok(resp).with_etag(etag))
}

#[utoipa::path(
    delete,
    path = "/internal/loadout/graffiti",
    tag = "Internal - Loadout",
    responses(
        (status = 200, description = "Graffiti removed", body = ApiResponse<RevisionResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Steam account not linked"),
        (status = 409, description = "Revision mismatch")
    )
)]
pub async fn delete_internal_graffiti(
    jwt: RequireJwt,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<ApiJson<RevisionResponse>, AppError> {
    let steam_id64 = require_linked_steam(&jwt, &headers)?;
    let expected = parse_if_match(&headers)?;
    let resp = state
        .loadout
        .delete_graffiti(&steam_id64, expected)
        .await
        .map_err(map_loadout_error)?;
    let etag = format_etag(resp.revision);
    Ok(ApiJson::ok(resp).with_etag(etag))
}

#[utoipa::path(
    get,
    path = "/server/loadout/weapons/{steamId64}",
    tag = "Server - Loadout",
    params(SteamIdParam),
    responses(
        (status = 200, description = "Player weapon skins retrieved", body = ApiResponse<WeaponSkinsCategoryResponse>),
        (status = 304, description = "Not modified"),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn get_server_weapons(
    _server: RequireServerKey,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<SteamIdParam>,
) -> Result<ApiJson<WeaponSkinsCategoryResponse>, AppError> {
    let steam_id64 = validate_steam_param(&param)?;
    let data = state
        .loadout
        .get_weapons(&steam_id64, None)
        .await
        .map_err(map_loadout_error)?;
    Ok(respond_with_etag(&headers, data.revision, data))
}

#[utoipa::path(
    get,
    path = "/server/loadout/knives/{steamId64}",
    tag = "Server - Loadout",
    params(SteamIdParam),
    responses(
        (status = 200, description = "Active knives retrieved", body = ApiResponse<KnivesCategoryResponse>),
        (status = 304, description = "Not modified"),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn get_server_knives(
    _server: RequireServerKey,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<SteamIdParam>,
) -> Result<ApiJson<KnivesCategoryResponse>, AppError> {
    let steam_id64 = validate_steam_param(&param)?;
    let data = state
        .loadout
        .get_knives(&steam_id64, true)
        .await
        .map_err(map_loadout_error)?;
    Ok(respond_with_etag(&headers, data.revision, data))
}

#[utoipa::path(
    get,
    path = "/server/loadout/gloves/{steamId64}",
    tag = "Server - Loadout",
    params(SteamIdParam),
    responses(
        (status = 200, description = "Active gloves retrieved", body = ApiResponse<GlovesCategoryResponse>),
        (status = 304, description = "Not modified"),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn get_server_gloves(
    _server: RequireServerKey,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<SteamIdParam>,
) -> Result<ApiJson<GlovesCategoryResponse>, AppError> {
    let steam_id64 = validate_steam_param(&param)?;
    let data = state
        .loadout
        .get_gloves(&steam_id64, true)
        .await
        .map_err(map_loadout_error)?;
    Ok(respond_with_etag(&headers, data.revision, data))
}

#[utoipa::path(
    get,
    path = "/server/loadout/agents/{steamId64}",
    tag = "Server - Loadout",
    params(SteamIdParam),
    responses(
        (status = 200, description = "Agents and patches retrieved", body = ApiResponse<AgentsCategoryResponse>),
        (status = 304, description = "Not modified"),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn get_server_agents(
    _server: RequireServerKey,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<SteamIdParam>,
) -> Result<ApiJson<AgentsCategoryResponse>, AppError> {
    let steam_id64 = validate_steam_param(&param)?;
    let data = state
        .loadout
        .get_agents(&steam_id64)
        .await
        .map_err(map_loadout_error)?;
    Ok(respond_with_etag(&headers, data.revision, data))
}

#[utoipa::path(
    get,
    path = "/server/loadout/music-kit/{steamId64}",
    tag = "Server - Loadout",
    params(SteamIdParam),
    responses(
        (status = 200, description = "Music kit retrieved", body = ApiResponse<MusicKitCategoryResponse>),
        (status = 304, description = "Not modified"),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn get_server_music_kit(
    _server: RequireServerKey,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<SteamIdParam>,
) -> Result<ApiJson<MusicKitCategoryResponse>, AppError> {
    let steam_id64 = validate_steam_param(&param)?;
    let data = state
        .loadout
        .get_music_kit(&steam_id64)
        .await
        .map_err(map_loadout_error)?;
    Ok(respond_with_etag(&headers, data.revision, data))
}

#[utoipa::path(
    get,
    path = "/server/loadout/pin/{steamId64}",
    tag = "Server - Loadout",
    params(SteamIdParam),
    responses(
        (status = 200, description = "Pin retrieved", body = ApiResponse<PinCategoryResponse>),
        (status = 304, description = "Not modified"),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn get_server_pin(
    _server: RequireServerKey,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<SteamIdParam>,
) -> Result<ApiJson<PinCategoryResponse>, AppError> {
    let steam_id64 = validate_steam_param(&param)?;
    let data = state
        .loadout
        .get_pin(&steam_id64)
        .await
        .map_err(map_loadout_error)?;
    Ok(respond_with_etag(&headers, data.revision, data))
}

#[utoipa::path(
    get,
    path = "/server/loadout/graffiti/{steamId64}",
    tag = "Server - Loadout",
    params(SteamIdParam),
    responses(
        (status = 200, description = "Graffiti retrieved", body = ApiResponse<GraffitiCategoryResponse>),
        (status = 304, description = "Not modified"),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn get_server_graffiti(
    _server: RequireServerKey,
    headers: HeaderMap,
    State(state): State<AppState>,
    AppPath(param): AppPath<SteamIdParam>,
) -> Result<ApiJson<GraffitiCategoryResponse>, AppError> {
    let steam_id64 = validate_steam_param(&param)?;
    let data = state
        .loadout
        .get_graffiti(&steam_id64)
        .await
        .map_err(map_loadout_error)?;
    Ok(respond_with_etag(&headers, data.revision, data))
}

#[utoipa::path(
    post,
    path = "/server/loadout/stattrak",
    tag = "Server - Loadout",
    request_body = StatTrakBatchRequest,
    responses(
        (status = 200, description = "StatTrak kills updated", body = ApiResponse<StatTrakBatchResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn post_server_stattrak(
    _server: RequireServerKey,
    State(state): State<AppState>,
    AppValid(body): AppValid<StatTrakBatchRequest>,
) -> Result<ApiJson<StatTrakBatchResponse>, AppError> {
    let resp = state
        .loadout
        .increment_stattrak_batch(&body)
        .await
        .map_err(map_loadout_error)?;
    Ok(ApiJson::ok(resp))
}

fn require_linked_steam(jwt: &RequireJwt, headers: &HeaderMap) -> Result<String, AppError> {
    let raw = match &jwt.0 {
        Some(claims) => claims.steam_id64.as_deref(),
        None => headers
            .get("x-dev-steam-id64")
            .and_then(|v| v.to_str().ok()),
    };

    let Some(candidate) = raw.map(str::trim).filter(|s| is_steam_id64(s)) else {
        return Err(AppError::Forbidden(String::from(
            "Steam account not linked",
        )));
    };

    Ok(candidate.to_owned())
}

fn validate_steam_param(param: &SteamIdParam) -> Result<String, AppError> {
    validate_params(param)?;
    let trimmed = param.steam_id64.trim();
    if !is_steam_id64(trimmed) {
        return Err(AppError::Validation(vec![ApiFieldError {
            field: String::from("steamId64"),
            message: String::from("Invalid SteamID64"),
            code: None,
        }]));
    }
    Ok(trimmed.to_owned())
}

fn parse_team(raw: &str) -> Result<LoadoutTeam, AppError> {
    LoadoutTeam::from_str_side(raw).ok_or_else(|| {
        AppError::Validation(vec![ApiFieldError {
            field: String::from("team"),
            message: String::from("Team must be ct or t"),
            code: None,
        }])
    })
}

fn parse_etag_value(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix("W/").unwrap_or(trimmed).trim();
    let unquoted = stripped
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(stripped);
    unquoted.parse::<u64>().ok()
}

fn parse_if_match(headers: &HeaderMap) -> Result<Option<u64>, AppError> {
    let Some(val) = headers.get(header::IF_MATCH) else {
        return Ok(None);
    };
    let raw = val
        .to_str()
        .map_err(|_| AppError::BadRequest(String::from("Invalid If-Match header")))?;
    let parsed = parse_etag_value(raw)
        .ok_or_else(|| AppError::BadRequest(String::from("Invalid If-Match revision")))?;
    Ok(Some(parsed))
}

fn format_etag(revision: u64) -> String {
    format!("\"{revision}\"")
}

fn respond_with_etag<T>(headers: &HeaderMap, revision: u64, data: T) -> ApiJson<T> {
    let etag = format_etag(revision);
    if let Some(inm) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    {
        let matches = inm
            .split(',')
            .any(|part| part.trim() == "*" || parse_etag_value(part) == Some(revision));
        if matches {
            return ApiJson::not_modified_with_etag(etag);
        }
    }
    ApiJson::ok(data).with_etag(etag)
}

fn validate_params<T: Validate<Context = ()>>(params: &T) -> Result<(), AppError> {
    params.validate().map_err(|report| {
        let errors = report
            .iter()
            .map(|(path, err)| ApiFieldError {
                field: path.to_string(),
                message: err.message().to_owned(),
                code: None,
            })
            .collect();
        AppError::Validation(errors)
    })
}

fn map_loadout_error(err: LoadoutServiceError) -> AppError {
    match err {
        LoadoutServiceError::Validation(errors) => AppError::Validation(errors),
        LoadoutServiceError::Conflict(msg) => AppError::Conflict(msg),
        LoadoutServiceError::ServiceUnavailable(msg) => AppError::ServiceUnavailable(msg),
        LoadoutServiceError::Database(db_err) => AppError::Database(db_err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_strong_and_weak_etags() {
        assert_eq!(parse_etag_value("\"12\""), Some(12));
        assert_eq!(parse_etag_value("W/\"7\""), Some(7));
        assert_eq!(parse_etag_value("42"), Some(42));
        assert_eq!(parse_etag_value("abc"), None);
    }

    #[test]
    fn parses_team_sides() {
        assert_eq!(parse_team("ct").unwrap(), LoadoutTeam::Ct);
        assert_eq!(parse_team("T").unwrap(), LoadoutTeam::T);
        assert!(parse_team("spec").is_err());
    }
}
