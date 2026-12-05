use axum::extract::State;
use axum::http::StatusCode;
use garde::Validate;

use crate::features::servers::dto::{
    CreateServerRequest, ExecuteRconRequest, QueryServer, RconExecutionResponse,
    ServerGroupSlugOrIdParam, ServerIdParam, ServerResponse, UpdateServerRequest,
};
use crate::features::servers::service::ServersServiceError;
use crate::infra::state::AppState;
use crate::web::auth::{OptionalJwt, RequireAdmin, RequireServerKey, has_admin_permission_if_jwt};
use crate::web::error::AppError;
use crate::web::extractors::{AppPath, AppQuery, AppValid};
use crate::web::permissions::{
    WEB_ADMIN_SERVERS_MANAGE, WEB_ADMIN_SERVERS_RCON, WEB_ADMIN_SERVERS_READ,
};
use crate::web::response::{ApiFieldError, ApiJson, ApiResponse, EmptyData};

#[utoipa::path(
    get,
    path = "/internal/servers",
    tag = "Internal - Servers",
    params(QueryServer),
    responses(
        (status = 200, description = "Paginated servers retrieved successfully", body = ApiResponse<Vec<ServerResponse>>),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Validation error"),
        (status = 500, description = "Database error")
    )
)]
pub async fn list_servers(
    OptionalJwt(claims): OptionalJwt,
    State(state): State<AppState>,
    AppQuery(query): AppQuery<QueryServer>,
) -> Result<ApiJson<Vec<ServerResponse>>, AppError> {
    query
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let include_hidden =
        has_admin_permission_if_jwt(&state, claims.as_ref(), WEB_ADMIN_SERVERS_READ).await;
    let (data, meta) = state
        .servers
        .find_all(&query, include_hidden)
        .await
        .map_err(map_servers_error)?;
    Ok(
        ApiJson::with_status(StatusCode::OK, data, "Servers retrieved successfully")
            .with_meta(meta),
    )
}

#[utoipa::path(
    get,
    path = "/internal/servers/by-group/{slugOrId}",
    tag = "Internal - Servers",
    params(ServerGroupSlugOrIdParam),
    responses(
        (status = 200, description = "Servers for specified mode retrieved successfully", body = ApiResponse<Vec<ServerResponse>>),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Validation error"),
        (status = 500, description = "Database error")
    )
)]
pub async fn list_servers_by_group(
    State(state): State<AppState>,
    AppPath(param): AppPath<ServerGroupSlugOrIdParam>,
) -> Result<ApiJson<Vec<ServerResponse>>, AppError> {
    param
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let trimmed = param.slug_or_id.trim().to_owned();
    let data = state
        .servers
        .find_by_group_slug(&trimmed)
        .await
        .map_err(map_servers_error)?;
    Ok(ApiJson::with_status(
        StatusCode::OK,
        data,
        format!("Servers for mode {trimmed} retrieved successfully"),
    ))
}

#[utoipa::path(
    get,
    path = "/internal/servers/{id}",
    tag = "Internal - Servers",
    params(ServerIdParam),
    responses(
        (status = 200, description = "Server details retrieved successfully", body = ApiResponse<ServerResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Server not found"),
        (status = 422, description = "Validation error"),
        (status = 500, description = "Database error")
    )
)]
pub async fn get_server_by_id(
    OptionalJwt(claims): OptionalJwt,
    State(state): State<AppState>,
    AppPath(param): AppPath<ServerIdParam>,
) -> Result<ApiJson<ServerResponse>, AppError> {
    param
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let include_hidden =
        has_admin_permission_if_jwt(&state, claims.as_ref(), WEB_ADMIN_SERVERS_READ).await;
    let data = state
        .servers
        .find_by_id(&param.id, include_hidden)
        .await
        .map_err(map_servers_error)?;
    Ok(ApiJson::with_status(
        StatusCode::OK,
        data,
        "Server details retrieved successfully",
    ))
}

#[utoipa::path(
    post,
    path = "/internal/servers",
    tag = "Internal - Servers",
    request_body = CreateServerRequest,
    responses(
        (status = 201, description = "Server created successfully", body = ApiResponse<ServerResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Referenced server group not found"),
        (status = 409, description = "Server address and port already exist"),
        (status = 422, description = "Validation error"),
        (status = 500, description = "Database error")
    )
)]
pub async fn create_server(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppValid(body): AppValid<CreateServerRequest>,
) -> Result<ApiJson<ServerResponse>, AppError> {
    admin.require(&[WEB_ADMIN_SERVERS_MANAGE])?;
    let data = state
        .servers
        .create(body)
        .await
        .map_err(map_servers_error)?;
    Ok(ApiJson::with_status(
        StatusCode::CREATED,
        data,
        "Server created successfully",
    ))
}

#[utoipa::path(
    patch,
    path = "/internal/servers/{id}",
    tag = "Internal - Servers",
    params(ServerIdParam),
    request_body = UpdateServerRequest,
    responses(
        (status = 200, description = "Server updated successfully", body = ApiResponse<ServerResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Server or group not found"),
        (status = 409, description = "Server address and port already exist"),
        (status = 422, description = "Validation error"),
        (status = 500, description = "Database error")
    )
)]
pub async fn update_server(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppPath(param): AppPath<ServerIdParam>,
    AppValid(body): AppValid<UpdateServerRequest>,
) -> Result<ApiJson<ServerResponse>, AppError> {
    admin.require(&[WEB_ADMIN_SERVERS_MANAGE])?;
    param
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let data = state
        .servers
        .update(&param.id, body)
        .await
        .map_err(map_servers_error)?;
    Ok(ApiJson::with_status(
        StatusCode::OK,
        data,
        "Server updated successfully",
    ))
}

#[utoipa::path(
    delete,
    path = "/internal/servers/{id}",
    tag = "Internal - Servers",
    params(ServerIdParam),
    responses(
        (status = 204, description = "Server deleted successfully"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Server not found"),
        (status = 422, description = "Validation error"),
        (status = 500, description = "Database error")
    )
)]
pub async fn delete_server(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppPath(param): AppPath<ServerIdParam>,
) -> Result<ApiJson<EmptyData>, AppError> {
    admin.require(&[WEB_ADMIN_SERVERS_MANAGE])?;
    param
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    state
        .servers
        .remove(&param.id)
        .await
        .map_err(map_servers_error)?;
    Ok(ApiJson::no_content())
}

#[utoipa::path(
    patch,
    path = "/internal/servers/{id}/maintenance",
    tag = "Internal - Servers",
    params(ServerIdParam),
    responses(
        (status = 200, description = "Server maintenance mode toggled", body = ApiResponse<ServerResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Server not found"),
        (status = 422, description = "Validation error"),
        (status = 500, description = "Database error")
    )
)]
pub async fn toggle_server_maintenance(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppPath(param): AppPath<ServerIdParam>,
) -> Result<ApiJson<ServerResponse>, AppError> {
    admin.require(&[WEB_ADMIN_SERVERS_MANAGE])?;
    param
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let data = state
        .servers
        .toggle_maintenance(&param.id)
        .await
        .map_err(map_servers_error)?;
    let message = if data.is_maintenance {
        "Server maintenance mode enabled"
    } else {
        "Server maintenance mode disabled"
    };
    Ok(ApiJson::with_status(StatusCode::OK, data, message))
}

#[utoipa::path(
    post,
    path = "/internal/servers/{id}/rcon",
    tag = "Internal - Servers",
    params(ServerIdParam),
    request_body = ExecuteRconRequest,
    responses(
        (status = 200, description = "RCON command executed successfully", body = ApiResponse<RconExecutionResponse>),
        (status = 400, description = "RCON not configured or invalid target"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Server not found"),
        (status = 422, description = "Validation error"),
        (status = 502, description = "RCON upstream failure"),
        (status = 500, description = "Database error")
    )
)]
pub async fn execute_server_rcon(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppPath(param): AppPath<ServerIdParam>,
    AppValid(body): AppValid<ExecuteRconRequest>,
) -> Result<ApiJson<RconExecutionResponse>, AppError> {
    admin.require(&[WEB_ADMIN_SERVERS_RCON])?;
    param
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let data = state
        .servers
        .execute_rcon(&param.id, &body.command)
        .await
        .map_err(map_servers_error)?;
    Ok(ApiJson::with_status(
        StatusCode::OK,
        data,
        "RCON command executed successfully",
    ))
}

#[utoipa::path(
    get,
    path = "/server/servers",
    tag = "Server - Servers",
    responses(
        (status = 200, description = "List of game servers retrieved", body = ApiResponse<Vec<ServerResponse>>),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Database error")
    )
)]
pub async fn list_server_servers(
    _server: RequireServerKey,
    State(state): State<AppState>,
) -> Result<ApiJson<Vec<ServerResponse>>, AppError> {
    let data = state
        .servers
        .find_all_for_game()
        .await
        .map_err(map_servers_error)?;
    Ok(ApiJson::ok(data))
}

fn map_servers_error(err: ServersServiceError) -> AppError {
    match err {
        ServersServiceError::NotFound(msg) => AppError::NotFound(msg),
        ServersServiceError::Conflict(msg) => AppError::Conflict(msg),
        ServersServiceError::BadRequest(msg) => AppError::BadRequest(msg),
        ServersServiceError::BadGateway(msg) => AppError::BadGateway(msg),
        ServersServiceError::Database(db_err) => AppError::Database(db_err),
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
