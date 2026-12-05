use axum::extract::State;
use axum::http::StatusCode;
use garde::Validate;

use crate::features::modes::dto::{
    CreateServerGroupRequest, ModeIdParam, QueryServerGroup, ServerGroupResponse,
    UpdateServerGroupRequest,
};
use crate::features::modes::service::ModesServiceError;
use crate::infra::state::AppState;
use crate::web::auth::RequireAdmin;
use crate::web::error::AppError;
use crate::web::extractors::{AppPath, AppQuery, AppValid};
use crate::web::permissions::WEB_ADMIN_MODES_MANAGE;
use crate::web::response::{ApiFieldError, ApiJson, ApiResponse, EmptyData};

#[utoipa::path(
    get,
    path = "/internal/modes",
    tag = "Internal - Modes",
    params(QueryServerGroup),
    responses(
        (status = 200, description = "List of server groups retrieved successfully", body = ApiResponse<Vec<ServerGroupResponse>>),
        (status = 401, description = "Unauthorized"),
        (status = 422, description = "Validation error"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 500, description = "Database error")
    )
)]
pub async fn list_modes(
    State(state): State<AppState>,
    AppQuery(query): AppQuery<QueryServerGroup>,
) -> Result<ApiJson<Vec<ServerGroupResponse>>, AppError> {
    query
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let data = state
        .modes
        .find_all(&query)
        .await
        .map_err(map_modes_error)?;
    Ok(ApiJson::with_status(
        StatusCode::OK,
        data,
        "Server groups retrieved successfully",
    ))
}

#[utoipa::path(
    get,
    path = "/internal/modes/{id}",
    tag = "Internal - Modes",
    params(ModeIdParam),
    responses(
        (status = 200, description = "Server group details retrieved successfully", body = ApiResponse<ServerGroupResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Server group not found"),
        (status = 422, description = "Validation error"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 500, description = "Database error")
    )
)]
pub async fn get_mode_by_id(
    State(state): State<AppState>,
    AppPath(param): AppPath<ModeIdParam>,
) -> Result<ApiJson<ServerGroupResponse>, AppError> {
    param
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let data = state
        .modes
        .find_by_id(&param.id)
        .await
        .map_err(map_modes_error)?;
    Ok(ApiJson::with_status(
        StatusCode::OK,
        data,
        "Server group retrieved successfully",
    ))
}

#[utoipa::path(
    post,
    path = "/internal/modes",
    tag = "Internal - Modes",
    request_body = CreateServerGroupRequest,
    responses(
        (status = 201, description = "Server group created successfully", body = ApiResponse<ServerGroupResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 409, description = "Server group slug already exists"),
        (status = 422, description = "Validation error"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 500, description = "Database error")
    )
)]
pub async fn create_mode(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppValid(body): AppValid<CreateServerGroupRequest>,
) -> Result<ApiJson<ServerGroupResponse>, AppError> {
    admin.require(&[WEB_ADMIN_MODES_MANAGE])?;
    let data = state.modes.create(body).await.map_err(map_modes_error)?;
    Ok(ApiJson::with_status(
        StatusCode::CREATED,
        data,
        "Server group created successfully",
    ))
}

#[utoipa::path(
    patch,
    path = "/internal/modes/{id}",
    tag = "Internal - Modes",
    params(ModeIdParam),
    request_body = UpdateServerGroupRequest,
    responses(
        (status = 200, description = "Server group updated successfully", body = ApiResponse<ServerGroupResponse>),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Server group not found"),
        (status = 409, description = "Server group slug already exists"),
        (status = 422, description = "Validation error"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 500, description = "Database error")
    )
)]
pub async fn update_mode(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppPath(param): AppPath<ModeIdParam>,
    AppValid(body): AppValid<UpdateServerGroupRequest>,
) -> Result<ApiJson<ServerGroupResponse>, AppError> {
    admin.require(&[WEB_ADMIN_MODES_MANAGE])?;
    param
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    let data = state
        .modes
        .update(&param.id, body)
        .await
        .map_err(map_modes_error)?;
    Ok(ApiJson::with_status(
        StatusCode::OK,
        data,
        "Server group updated successfully",
    ))
}

#[utoipa::path(
    delete,
    path = "/internal/modes/{id}",
    tag = "Internal - Modes",
    params(ModeIdParam),
    responses(
        (status = 204, description = "Server group deleted successfully"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Server group not found"),
        (status = 422, description = "Validation error"),
        (status = 429, description = "Rate limit exceeded"),
        (status = 500, description = "Database error")
    )
)]
pub async fn delete_mode(
    admin: RequireAdmin,
    State(state): State<AppState>,
    AppPath(param): AppPath<ModeIdParam>,
) -> Result<ApiJson<EmptyData>, AppError> {
    admin.require(&[WEB_ADMIN_MODES_MANAGE])?;
    param
        .validate()
        .map_err(|err| map_validation_errors(&err))?;
    state
        .modes
        .remove(&param.id)
        .await
        .map_err(map_modes_error)?;
    Ok(ApiJson::no_content())
}

fn map_modes_error(err: ModesServiceError) -> AppError {
    match err {
        ModesServiceError::NotFound(msg) => AppError::NotFound(msg),
        ModesServiceError::SlugConflict(msg) => AppError::Conflict(msg),
        ModesServiceError::Database(db_err) => AppError::Database(db_err),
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
