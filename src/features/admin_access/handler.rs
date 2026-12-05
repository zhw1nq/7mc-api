use axum::extract::State;
use axum::http::StatusCode;
use garde::Validate;

use crate::features::admin_access::dto::{
    AdminGroupResponse, AdminGroupSlugParam, AdminResponse, AdminSteamIdParam,
    CreateAdminGroupRequest, CreateAdminRequest, EffectiveAdminAccessResponse, QueryAdminDto,
    ServerAdminItem, ServerAdminSyncResponse, ServerCheckAdminQuery, ServerGroupItem,
    UpdateAdminGroupRequest, UpdateAdminRequest,
};
use crate::features::admin_access::service::AdminAccessServiceError;
use crate::infra::state::AppState;
use crate::web::auth::{RequireAdmin, RequireServerKey};
use crate::web::error::AppError;
use crate::web::extractors::{AppPath, AppQuery, AppValid};
use crate::web::permissions::{
    WEB_ADMIN_ACCESS_MANAGE, WEB_ADMIN_ACCESS_READ, WEB_ADMIN_GROUP_MANAGE, WEB_ADMIN_GROUP_READ,
};
use crate::web::response::{ApiFieldError, ApiJson, ApiResponse, EmptyData};

#[utoipa::path(
    get,
    path = "/internal/admins",
    tag = "Internal - Admin Access",
    params(QueryAdminDto),
    responses(
        (status = 200, description = "Admins retrieved successfully", body = ApiResponse<Vec<AdminResponse>>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 422, description = "Validation error"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 500, description = "Database error")
    )
)]
pub async fn list_admins(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppQuery(query): AppQuery<QueryAdminDto>,
) -> Result<ApiJson<Vec<AdminResponse>>, AppError> {
    admin.require(&[WEB_ADMIN_ACCESS_READ])?;
    query
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let (data, meta) = state
        .admin_access
        .list_admins(&query)
        .await
        .map_err(map_admin_access_error)?;
    Ok(ApiJson::with_status(StatusCode::OK, data, "Admins retrieved successfully").with_meta(meta))
}

#[utoipa::path(
    post,
    path = "/internal/admins",
    tag = "Internal - Admin Access",
    request_body = CreateAdminRequest,
    responses(
        (status = 201, description = "Admin created successfully", body = ApiResponse<AdminResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Linked Steam profile or admin group not found"),
        (status = 409, description = "Admin identity already exists or portal user inactive"),
        (status = 422, description = "Validation error"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 500, description = "Database error")
    )
)]
pub async fn create_admin(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppValid(body): AppValid<CreateAdminRequest>,
) -> Result<ApiJson<AdminResponse>, AppError> {
    admin.require(&[WEB_ADMIN_ACCESS_MANAGE])?;
    let data = state
        .admin_access
        .create_admin(body)
        .await
        .map_err(map_admin_access_error)?;
    Ok(ApiJson::with_status(
        StatusCode::CREATED,
        data,
        "Admin created successfully",
    ))
}

#[utoipa::path(
    get,
    path = "/internal/admins/{steamId64}",
    tag = "Internal - Admin Access",
    params(AdminSteamIdParam),
    responses(
        (status = 200, description = "Admin retrieved successfully", body = ApiResponse<AdminResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Admin not found"),
        (status = 422, description = "Validation error"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 500, description = "Database error")
    )
)]
pub async fn get_admin(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppPath(param): AppPath<AdminSteamIdParam>,
) -> Result<ApiJson<AdminResponse>, AppError> {
    admin.require(&[WEB_ADMIN_ACCESS_READ])?;
    param
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let data = state
        .admin_access
        .get_admin(&param.steam_id64)
        .await
        .map_err(map_admin_access_error)?;
    Ok(ApiJson::with_status(
        StatusCode::OK,
        data,
        "Admin retrieved successfully",
    ))
}

#[utoipa::path(
    patch,
    path = "/internal/admins/{steamId64}",
    tag = "Internal - Admin Access",
    params(AdminSteamIdParam),
    request_body = UpdateAdminRequest,
    responses(
        (status = 200, description = "Admin updated successfully", body = ApiResponse<AdminResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Admin or group not found"),
        (status = 422, description = "Validation error"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 500, description = "Database error")
    )
)]
pub async fn update_admin(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppPath(param): AppPath<AdminSteamIdParam>,
    AppValid(body): AppValid<UpdateAdminRequest>,
) -> Result<ApiJson<AdminResponse>, AppError> {
    admin.require(&[WEB_ADMIN_ACCESS_MANAGE])?;
    param
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let data = state
        .admin_access
        .update_admin(&param.steam_id64, body)
        .await
        .map_err(map_admin_access_error)?;
    Ok(ApiJson::with_status(
        StatusCode::OK,
        data,
        "Admin updated successfully",
    ))
}

#[utoipa::path(
    delete,
    path = "/internal/admins/{steamId64}",
    tag = "Internal - Admin Access",
    params(AdminSteamIdParam),
    responses(
        (status = 204, description = "Admin revoked successfully"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Admin not found"),
        (status = 422, description = "Validation error"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 500, description = "Database error")
    )
)]
pub async fn revoke_admin(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppPath(param): AppPath<AdminSteamIdParam>,
) -> Result<ApiJson<EmptyData>, AppError> {
    admin.require(&[WEB_ADMIN_ACCESS_MANAGE])?;
    param
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    state
        .admin_access
        .revoke_admin(&param.steam_id64)
        .await
        .map_err(map_admin_access_error)?;
    Ok(ApiJson::no_content())
}

#[utoipa::path(
    get,
    path = "/internal/admins/{steamId64}/effective-access",
    tag = "Internal - Admin Access",
    params(AdminSteamIdParam),
    responses(
        (status = 200, description = "Effective admin access retrieved successfully", body = ApiResponse<Option<EffectiveAdminAccessResponse>>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Linked Steam profile not found"),
        (status = 409, description = "Portal user inactive"),
        (status = 422, description = "Validation error"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 500, description = "Database error")
    )
)]
pub async fn get_effective_access(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppPath(param): AppPath<AdminSteamIdParam>,
) -> Result<ApiJson<Option<EffectiveAdminAccessResponse>>, AppError> {
    admin.require(&[WEB_ADMIN_ACCESS_READ])?;
    param
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let data = state
        .admin_access
        .get_effective_access(&param.steam_id64)
        .await
        .map_err(map_admin_access_error)?;
    Ok(ApiJson::with_status(
        StatusCode::OK,
        data,
        "Effective admin access retrieved successfully",
    ))
}

#[utoipa::path(
    get,
    path = "/internal/admin-groups",
    tag = "Internal - Admin Access",
    params(QueryAdminDto),
    responses(
        (status = 200, description = "Admin groups retrieved successfully", body = ApiResponse<Vec<AdminGroupResponse>>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 422, description = "Validation error"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 500, description = "Database error")
    )
)]
pub async fn list_admin_groups(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppQuery(query): AppQuery<QueryAdminDto>,
) -> Result<ApiJson<Vec<AdminGroupResponse>>, AppError> {
    admin.require(&[WEB_ADMIN_GROUP_READ])?;
    query
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let (data, meta) = state
        .admin_access
        .list_groups(&query)
        .await
        .map_err(map_admin_access_error)?;
    Ok(
        ApiJson::with_status(StatusCode::OK, data, "Admin groups retrieved successfully")
            .with_meta(meta),
    )
}

#[utoipa::path(
    post,
    path = "/internal/admin-groups",
    tag = "Internal - Admin Access",
    request_body = CreateAdminGroupRequest,
    responses(
        (status = 201, description = "Admin group created successfully", body = ApiResponse<AdminGroupResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 409, description = "Admin group slug already exists"),
        (status = 422, description = "Validation error"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 500, description = "Database error")
    )
)]
pub async fn create_admin_group(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppValid(body): AppValid<CreateAdminGroupRequest>,
) -> Result<ApiJson<AdminGroupResponse>, AppError> {
    admin.require(&[WEB_ADMIN_GROUP_MANAGE])?;
    let data = state
        .admin_access
        .create_group(body)
        .await
        .map_err(map_admin_access_error)?;
    Ok(ApiJson::with_status(
        StatusCode::CREATED,
        data,
        "Admin group created successfully",
    ))
}

#[utoipa::path(
    get,
    path = "/internal/admin-groups/{slug}",
    tag = "Internal - Admin Access",
    params(AdminGroupSlugParam),
    responses(
        (status = 200, description = "Admin group retrieved successfully", body = ApiResponse<AdminGroupResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Admin group not found"),
        (status = 422, description = "Validation error"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 500, description = "Database error")
    )
)]
pub async fn get_admin_group(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppPath(param): AppPath<AdminGroupSlugParam>,
) -> Result<ApiJson<AdminGroupResponse>, AppError> {
    admin.require(&[WEB_ADMIN_GROUP_READ])?;
    param
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let data = state
        .admin_access
        .get_group(&param.slug)
        .await
        .map_err(map_admin_access_error)?;
    Ok(ApiJson::with_status(
        StatusCode::OK,
        data,
        "Admin group retrieved successfully",
    ))
}

#[utoipa::path(
    patch,
    path = "/internal/admin-groups/{slug}",
    tag = "Internal - Admin Access",
    params(AdminGroupSlugParam),
    request_body = UpdateAdminGroupRequest,
    responses(
        (status = 200, description = "Admin group updated successfully", body = ApiResponse<AdminGroupResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Admin group not found"),
        (status = 409, description = "Admin group slug already exists"),
        (status = 422, description = "Validation error"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 500, description = "Database error")
    )
)]
pub async fn update_admin_group(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppPath(param): AppPath<AdminGroupSlugParam>,
    AppValid(body): AppValid<UpdateAdminGroupRequest>,
) -> Result<ApiJson<AdminGroupResponse>, AppError> {
    admin.require(&[WEB_ADMIN_GROUP_MANAGE])?;
    param
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let data = state
        .admin_access
        .update_group(&param.slug, body)
        .await
        .map_err(map_admin_access_error)?;
    Ok(ApiJson::with_status(
        StatusCode::OK,
        data,
        "Admin group updated successfully",
    ))
}

#[utoipa::path(
    delete,
    path = "/internal/admin-groups/{slug}",
    tag = "Internal - Admin Access",
    params(AdminGroupSlugParam),
    responses(
        (status = 204, description = "Admin group deleted successfully"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Admin group not found"),
        (status = 422, description = "Validation error"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 500, description = "Database error")
    )
)]
pub async fn delete_admin_group(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppPath(param): AppPath<AdminGroupSlugParam>,
) -> Result<ApiJson<EmptyData>, AppError> {
    admin.require(&[WEB_ADMIN_GROUP_MANAGE])?;
    param
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    state
        .admin_access
        .delete_group(&param.slug)
        .await
        .map_err(map_admin_access_error)?;
    Ok(ApiJson::no_content())
}

#[utoipa::path(
    get,
    path = "/server/admins/sync",
    tag = "Server - Admin Access",
    responses(
        (status = 200, description = "Preloaded active admins and groups result", body = ApiResponse<ServerAdminSyncResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Database error")
    )
)]
pub async fn sync_server_admins(
    _server: RequireServerKey,
    State(state): State<AppState>,
) -> Result<ApiJson<ServerAdminSyncResponse>, AppError> {
    let data = state
        .admin_access
        .sync_for_game_server()
        .await
        .map_err(map_admin_access_error)?;
    Ok(ApiJson::ok(data))
}

#[utoipa::path(
    get,
    path = "/server/admins/groups",
    tag = "Server - Admin Access",
    responses(
        (status = 200, description = "All admin groups retrieved", body = ApiResponse<Vec<ServerGroupItem>>),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Database error")
    )
)]
pub async fn get_server_admin_groups(
    _server: RequireServerKey,
    State(state): State<AppState>,
) -> Result<ApiJson<Vec<ServerGroupItem>>, AppError> {
    let data = state
        .admin_access
        .get_groups_for_game_server()
        .await
        .map_err(map_admin_access_error)?;
    Ok(ApiJson::ok(data))
}

#[utoipa::path(
    get,
    path = "/server/admins/check",
    tag = "Server - Admin Access",
    params(ServerCheckAdminQuery),
    responses(
        (status = 200, description = "Active admin details or null", body = ApiResponse<Option<ServerAdminItem>>),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Validation error"),
        (status = 500, description = "Database error")
    )
)]
pub async fn check_server_admin(
    _server: RequireServerKey,
    State(state): State<AppState>,
    AppQuery(query): AppQuery<ServerCheckAdminQuery>,
) -> Result<ApiJson<Option<ServerAdminItem>>, AppError> {
    query
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let data = state
        .admin_access
        .check_admin_for_game_server(&query.steam_id64)
        .await
        .map_err(map_admin_access_error)?;
    Ok(ApiJson::ok(data))
}

fn map_admin_access_error(err: AdminAccessServiceError) -> AppError {
    match err {
        AdminAccessServiceError::NotFound(msg) => AppError::NotFound(msg),
        AdminAccessServiceError::Conflict(msg) => AppError::Conflict(msg),
        AdminAccessServiceError::BadRequest(msg) => AppError::BadRequest(msg),
        AdminAccessServiceError::Database(db_err) => AppError::Database(db_err),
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
