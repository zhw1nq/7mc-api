use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use garde::Validate;
use serde_json::Value;

use crate::features::cs2_catalog::catalog::{Cs2Category, Cs2Language};
use crate::features::cs2_catalog::dto::{
    Cs2CategoryParam, Cs2ItemParam, Cs2LanguageParam, Cs2LanguagesResponse, Cs2PurgeQuery,
    Cs2PurgeResponse, Cs2Query, Cs2StatusResponse, Cs2SyncJobStatus, Cs2SyncRequest,
};
use crate::features::cs2_catalog::service::Cs2ServiceError;
use crate::infra::state::AppState;
use crate::web::auth::RequireAdmin;
use crate::web::error::AppError;
use crate::web::response::{ApiFieldError, ApiJson, ApiRawJson, ApiResponse};

#[utoipa::path(
    get,
    path = "/internal/cs2/data/status",
    tag = "Internal - CS2 Data",
    responses(
        (status = 200, description = "CS2 dataset cache status retrieved", body = ApiResponse<Cs2StatusResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden")
    )
)]
pub async fn get_cs2_status(
    admin: RequireAdmin,
    State(state): State<AppState>,
) -> Result<ApiJson<Cs2StatusResponse>, AppError> {
    admin.require(&["cs2.data.read"])?;
    let status = state.cs2_catalog.get_status().await;
    Ok(ApiJson::ok(status).with_cache(&state.config.cache_control.json.cs2_admin))
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/languages",
    tag = "Internal - CS2 Data",
    responses(
        (status = 200, description = "Supported CS2 languages retrieved", body = ApiResponse<Cs2LanguagesResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden")
    )
)]
pub async fn get_cs2_languages(
    admin: RequireAdmin,
    State(state): State<AppState>,
) -> Result<ApiJson<Cs2LanguagesResponse>, AppError> {
    admin.require(&["cs2.data.read"])?;
    let data = state.cs2_catalog.get_supported_languages();
    Ok(ApiJson::ok(data).with_cache(&state.config.cache_control.json.cs2_catalog))
}

#[utoipa::path(
    post,
    path = "/internal/cs2/data/sync",
    tag = "Internal - CS2 Data",
    request_body = Cs2SyncRequest,
    responses(
        (status = 202, description = "CS2 background sync triggered", body = ApiResponse<Cs2SyncJobStatus>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 422, description = "Invalid language codes")
    )
)]
pub async fn sync_cs2_languages(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Json(body): Json<Cs2SyncRequest>,
) -> Result<ApiJson<Cs2SyncJobStatus>, AppError> {
    admin.require(&["cs2.data.sync"])?;
    body.validate().map_err(|err| map_validation_errors(&err))?;
    let languages = resolve_sync_languages(body.languages.as_deref())?;
    let job = state.cs2_catalog.trigger_sync(languages).await;
    Ok(ApiJson::with_status(
        StatusCode::ACCEPTED,
        job,
        "CS2 background synchronization started",
    )
    .with_cache(&state.config.cache_control.json.cs2_admin))
}

#[utoipa::path(
    delete,
    path = "/internal/cs2/data/cache",
    tag = "Internal - CS2 Data",
    params(Cs2PurgeQuery),
    responses(
        (status = 200, description = "CS2 dataset cache purged", body = ApiResponse<Cs2PurgeResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 422, description = "Invalid language code")
    )
)]
pub async fn purge_cs2_cache(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Query(query): Query<Cs2PurgeQuery>,
) -> Result<ApiJson<Cs2PurgeResponse>, AppError> {
    admin.require(&["cs2.cache.invalidate"])?;
    query
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let target = match query.language.as_deref() {
        Some(raw) if !raw.trim().is_empty() => Some(parse_language(raw)?),
        _ => None,
    };
    let result = state.cs2_catalog.purge_cache(target).await;
    Ok(ApiJson::ok(result).with_cache(&state.config.cache_control.json.cs2_admin))
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/item/{id}",
    tag = "Internal - CS2 Data",
    params(Cs2ItemParam, Cs2Query),
    responses(
        (status = 200, description = "CS2 item retrieved", body = ApiResponse<Value>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "CS2 item not found"),
        (status = 422, description = "Invalid request parameters"),
        (status = 502, description = "CS2 upstream failure")
    )
)]
pub async fn get_cs2_item_by_id(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2ItemParam>,
    Query(query): Query<Cs2Query>,
) -> Result<ApiJson<Value>, AppError> {
    admin.require(&["cs2.data.read"])?;
    param
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    query
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let language = parse_language(&param.language)?;
    let refresh = parse_refresh_flag(query.refresh.as_deref())?;
    if refresh {
        admin.require(&["cs2.data.sync"])?;
    }
    let item = state
        .cs2_catalog
        .get_item_by_id(language, &param.id, refresh)
        .await
        .map_err(map_cs2_error)?;

    Ok(ApiJson::ok(item).with_cache(&state.config.cache_control.json.cs2_catalog))
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/skins",
    tag = "Internal - CS2 Data",
    params(Cs2LanguageParam, Cs2Query),
    responses((status = 200, description = "CS2 skins retrieved"), (status = 401, description = "Unauthorized"), (status = 403, description = "Forbidden"))
)]
pub async fn get_cs2_skins(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2LanguageParam>,
    Query(query): Query<Cs2Query>,
) -> Result<Response, AppError> {
    admin.require(&["cs2.data.read"])?;
    serve_category(&admin, &state, &param.language, Cs2Category::Skins, &query).await
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/skins-not-grouped",
    tag = "Internal - CS2 Data",
    params(Cs2LanguageParam, Cs2Query),
    responses((status = 200, description = "CS2 skins (not grouped) retrieved"), (status = 401, description = "Unauthorized"), (status = 403, description = "Forbidden"))
)]
pub async fn get_cs2_skins_not_grouped(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2LanguageParam>,
    Query(query): Query<Cs2Query>,
) -> Result<Response, AppError> {
    admin.require(&["cs2.data.read"])?;
    serve_category(
        &admin,
        &state,
        &param.language,
        Cs2Category::SkinsNotGrouped,
        &query,
    )
    .await
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/stickers",
    tag = "Internal - CS2 Data",
    params(Cs2LanguageParam, Cs2Query),
    responses((status = 200, description = "CS2 stickers retrieved"), (status = 401, description = "Unauthorized"), (status = 403, description = "Forbidden"))
)]
pub async fn get_cs2_stickers(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2LanguageParam>,
    Query(query): Query<Cs2Query>,
) -> Result<Response, AppError> {
    admin.require(&["cs2.data.read"])?;
    serve_category(
        &admin,
        &state,
        &param.language,
        Cs2Category::Stickers,
        &query,
    )
    .await
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/sticker-slabs",
    tag = "Internal - CS2 Data",
    params(Cs2LanguageParam, Cs2Query),
    responses((status = 200, description = "CS2 sticker slabs retrieved"), (status = 401, description = "Unauthorized"), (status = 403, description = "Forbidden"))
)]
pub async fn get_cs2_sticker_slabs(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2LanguageParam>,
    Query(query): Query<Cs2Query>,
) -> Result<Response, AppError> {
    admin.require(&["cs2.data.read"])?;
    serve_category(
        &admin,
        &state,
        &param.language,
        Cs2Category::StickerSlabs,
        &query,
    )
    .await
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/keychains",
    tag = "Internal - CS2 Data",
    params(Cs2LanguageParam, Cs2Query),
    responses((status = 200, description = "CS2 keychains retrieved"), (status = 401, description = "Unauthorized"), (status = 403, description = "Forbidden"))
)]
pub async fn get_cs2_keychains(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2LanguageParam>,
    Query(query): Query<Cs2Query>,
) -> Result<Response, AppError> {
    admin.require(&["cs2.data.read"])?;
    serve_category(
        &admin,
        &state,
        &param.language,
        Cs2Category::Keychains,
        &query,
    )
    .await
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/collections",
    tag = "Internal - CS2 Data",
    params(Cs2LanguageParam, Cs2Query),
    responses((status = 200, description = "CS2 collections retrieved"), (status = 401, description = "Unauthorized"), (status = 403, description = "Forbidden"))
)]
pub async fn get_cs2_collections(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2LanguageParam>,
    Query(query): Query<Cs2Query>,
) -> Result<Response, AppError> {
    admin.require(&["cs2.data.read"])?;
    serve_category(
        &admin,
        &state,
        &param.language,
        Cs2Category::Collections,
        &query,
    )
    .await
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/crates",
    tag = "Internal - CS2 Data",
    params(Cs2LanguageParam, Cs2Query),
    responses((status = 200, description = "CS2 crates retrieved"), (status = 401, description = "Unauthorized"), (status = 403, description = "Forbidden"))
)]
pub async fn get_cs2_crates(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2LanguageParam>,
    Query(query): Query<Cs2Query>,
) -> Result<Response, AppError> {
    admin.require(&["cs2.data.read"])?;
    serve_category(&admin, &state, &param.language, Cs2Category::Crates, &query).await
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/keys",
    tag = "Internal - CS2 Data",
    params(Cs2LanguageParam, Cs2Query),
    responses((status = 200, description = "CS2 keys retrieved"), (status = 401, description = "Unauthorized"), (status = 403, description = "Forbidden"))
)]
pub async fn get_cs2_keys(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2LanguageParam>,
    Query(query): Query<Cs2Query>,
) -> Result<Response, AppError> {
    admin.require(&["cs2.data.read"])?;
    serve_category(&admin, &state, &param.language, Cs2Category::Keys, &query).await
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/collectibles",
    tag = "Internal - CS2 Data",
    params(Cs2LanguageParam, Cs2Query),
    responses((status = 200, description = "CS2 collectibles retrieved"), (status = 401, description = "Unauthorized"), (status = 403, description = "Forbidden"))
)]
pub async fn get_cs2_collectibles(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2LanguageParam>,
    Query(query): Query<Cs2Query>,
) -> Result<Response, AppError> {
    admin.require(&["cs2.data.read"])?;
    serve_category(
        &admin,
        &state,
        &param.language,
        Cs2Category::Collectibles,
        &query,
    )
    .await
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/agents",
    tag = "Internal - CS2 Data",
    params(Cs2LanguageParam, Cs2Query),
    responses((status = 200, description = "CS2 agents retrieved"), (status = 401, description = "Unauthorized"), (status = 403, description = "Forbidden"))
)]
pub async fn get_cs2_agents(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2LanguageParam>,
    Query(query): Query<Cs2Query>,
) -> Result<Response, AppError> {
    admin.require(&["cs2.data.read"])?;
    serve_category(&admin, &state, &param.language, Cs2Category::Agents, &query).await
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/patches",
    tag = "Internal - CS2 Data",
    params(Cs2LanguageParam, Cs2Query),
    responses((status = 200, description = "CS2 patches retrieved"), (status = 401, description = "Unauthorized"), (status = 403, description = "Forbidden"))
)]
pub async fn get_cs2_patches(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2LanguageParam>,
    Query(query): Query<Cs2Query>,
) -> Result<Response, AppError> {
    admin.require(&["cs2.data.read"])?;
    serve_category(
        &admin,
        &state,
        &param.language,
        Cs2Category::Patches,
        &query,
    )
    .await
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/graffiti",
    tag = "Internal - CS2 Data",
    params(Cs2LanguageParam, Cs2Query),
    responses((status = 200, description = "CS2 graffiti retrieved"), (status = 401, description = "Unauthorized"), (status = 403, description = "Forbidden"))
)]
pub async fn get_cs2_graffiti(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2LanguageParam>,
    Query(query): Query<Cs2Query>,
) -> Result<Response, AppError> {
    admin.require(&["cs2.data.read"])?;
    serve_category(
        &admin,
        &state,
        &param.language,
        Cs2Category::Graffiti,
        &query,
    )
    .await
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/music-kits",
    tag = "Internal - CS2 Data",
    params(Cs2LanguageParam, Cs2Query),
    responses((status = 200, description = "CS2 music kits retrieved"), (status = 401, description = "Unauthorized"), (status = 403, description = "Forbidden"))
)]
pub async fn get_cs2_music_kits(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2LanguageParam>,
    Query(query): Query<Cs2Query>,
) -> Result<Response, AppError> {
    admin.require(&["cs2.data.read"])?;
    serve_category(
        &admin,
        &state,
        &param.language,
        Cs2Category::MusicKits,
        &query,
    )
    .await
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/base-weapons",
    tag = "Internal - CS2 Data",
    params(Cs2LanguageParam, Cs2Query),
    responses((status = 200, description = "CS2 base weapons retrieved"), (status = 401, description = "Unauthorized"), (status = 403, description = "Forbidden"))
)]
pub async fn get_cs2_base_weapons(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2LanguageParam>,
    Query(query): Query<Cs2Query>,
) -> Result<Response, AppError> {
    admin.require(&["cs2.data.read"])?;
    serve_category(
        &admin,
        &state,
        &param.language,
        Cs2Category::BaseWeapons,
        &query,
    )
    .await
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/highlights",
    tag = "Internal - CS2 Data",
    params(Cs2LanguageParam, Cs2Query),
    responses((status = 200, description = "CS2 tournament highlights retrieved"), (status = 401, description = "Unauthorized"), (status = 403, description = "Forbidden"))
)]
pub async fn get_cs2_highlights(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2LanguageParam>,
    Query(query): Query<Cs2Query>,
) -> Result<Response, AppError> {
    admin.require(&["cs2.data.read"])?;
    serve_category(
        &admin,
        &state,
        &param.language,
        Cs2Category::Highlights,
        &query,
    )
    .await
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/pets",
    tag = "Internal - CS2 Data",
    params(Cs2LanguageParam, Cs2Query),
    responses((status = 200, description = "CS2 pets retrieved"), (status = 401, description = "Unauthorized"), (status = 403, description = "Forbidden"))
)]
pub async fn get_cs2_pets(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2LanguageParam>,
    Query(query): Query<Cs2Query>,
) -> Result<Response, AppError> {
    admin.require(&["cs2.data.read"])?;
    serve_category(&admin, &state, &param.language, Cs2Category::Pets, &query).await
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/inventory",
    tag = "Internal - CS2 Data",
    params(Cs2LanguageParam, Cs2Query),
    responses((status = 200, description = "CS2 inventory retrieved"), (status = 401, description = "Unauthorized"), (status = 403, description = "Forbidden"))
)]
pub async fn get_cs2_inventory(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2LanguageParam>,
    Query(query): Query<Cs2Query>,
) -> Result<Response, AppError> {
    admin.require(&["cs2.data.read"])?;
    serve_category(
        &admin,
        &state,
        &param.language,
        Cs2Category::Inventory,
        &query,
    )
    .await
}

#[utoipa::path(
    get,
    path = "/internal/cs2/data/{language}/{category}",
    tag = "Internal - CS2 Data",
    params(Cs2CategoryParam, Cs2Query),
    responses(
        (status = 200, description = "CS2 category dataset retrieved"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Dataset not found"),
        (status = 422, description = "Invalid language or category")
    )
)]
pub async fn get_cs2_category(
    admin: RequireAdmin,
    State(state): State<AppState>,
    Path(param): Path<Cs2CategoryParam>,
    Query(query): Query<Cs2Query>,
) -> Result<Response, AppError> {
    admin.require(&["cs2.data.read"])?;
    let category = parse_category(&param.category)?;
    serve_category(&admin, &state, &param.language, category, &query).await
}

async fn serve_category(
    admin: &RequireAdmin,
    state: &AppState,
    raw_language: &str,
    category: Cs2Category,
    query: &Cs2Query,
) -> Result<Response, AppError> {
    query
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let language = parse_language(raw_language)?;
    let refresh = parse_refresh_flag(query.refresh.as_deref())?;
    if refresh {
        admin.require(&["cs2.data.sync"])?;
    }
    let search = query
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(keyword) = search {
        let filtered = state
            .cs2_catalog
            .search_category(language, category, refresh, keyword)
            .await
            .map_err(map_cs2_error)?;
        return Ok(ApiJson::ok(filtered)
            .with_cache(&state.config.cache_control.json.cs2_catalog)
            .into_response());
    }

    let raw_bytes = state
        .cs2_catalog
        .get_category_raw_bytes(language, category, refresh)
        .await
        .map_err(map_cs2_error)?;

    Ok(ApiRawJson::ok(raw_bytes)
        .with_cache(&state.config.cache_control.json.cs2_catalog)
        .into_response())
}

fn parse_language(raw: &str) -> Result<Cs2Language, AppError> {
    Cs2Language::from_code(raw).ok_or_else(|| {
        AppError::Validation(vec![ApiFieldError {
            field: String::from("language"),
            message: format!(
                "Invalid language code. Supported: {}",
                Cs2Language::supported_codes_csv()
            ),
            code: None,
        }])
    })
}

fn parse_category(raw: &str) -> Result<Cs2Category, AppError> {
    Cs2Category::from_slug(raw).ok_or_else(|| {
        AppError::Validation(vec![ApiFieldError {
            field: String::from("category"),
            message: format!(
                "Invalid category. Supported: {}",
                Cs2Category::supported_slugs_csv()
            ),
            code: None,
        }])
    })
}

fn parse_refresh_flag(raw: Option<&str>) -> Result<bool, AppError> {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(false);
    };
    if val.eq_ignore_ascii_case("true") || val == "1" {
        Ok(true)
    } else if val.eq_ignore_ascii_case("false") || val == "0" {
        Ok(false)
    } else {
        Err(AppError::Validation(vec![ApiFieldError {
            field: String::from("refresh"),
            message: String::from("Expected boolean value for refresh"),
            code: None,
        }]))
    }
}

fn resolve_sync_languages(raw: Option<&[String]>) -> Result<Vec<Cs2Language>, AppError> {
    let Some(list) = raw else {
        return Ok(Cs2Language::ALL.to_vec());
    };
    if list.is_empty()
        || list
            .iter()
            .any(|item| item.trim().eq_ignore_ascii_case("all"))
    {
        return Ok(Cs2Language::ALL.to_vec());
    }

    let mut parsed = Vec::with_capacity(list.len());
    for entry in list {
        let lang = parse_language(entry)?;
        if !parsed.contains(&lang) {
            parsed.push(lang);
        }
    }
    Ok(parsed)
}

fn map_cs2_error(err: Cs2ServiceError) -> AppError {
    match err {
        Cs2ServiceError::NotFound => {
            AppError::NotFound(String::from("CS2 catalog resource not found"))
        }
        Cs2ServiceError::CircuitOpen => AppError::ServiceUnavailable(String::from(
            "CS2 catalog service is temporarily unavailable",
        )),
        Cs2ServiceError::RateLimited => {
            AppError::TooManyRequests(String::from("CS2 upstream concurrency limit reached"))
        }
        Cs2ServiceError::UpstreamHttp(_) | Cs2ServiceError::Transport => {
            AppError::BadGateway(String::from("CS2 upstream request failed"))
        }
        Cs2ServiceError::StorageFailure => {
            AppError::Internal(anyhow::anyhow!("CS2 local catalog storage error"))
        }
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
