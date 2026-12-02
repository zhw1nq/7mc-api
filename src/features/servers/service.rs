use std::collections::HashMap;

use sqlx::MySqlPool;
use uuid::Uuid;

use crate::features::modes::service::{ModesService, canonicalize_uuid, escape_like_pattern};
use crate::features::servers::dto::{
    CreateServerRequest, QueryServer, RconExecutionResponse, ServerResponse, UpdateServerRequest,
};
use crate::features::servers::model::{ServerEngine, ServerRow, ServerVisibility};
use crate::features::servers::rcon::{self, RconError};
use crate::features::servers::repo::{self, NewServerRecord, ServerListFilter, UpdateServerRecord};
use crate::web::response::PaginationMeta;

const DEFAULT_PORT: u16 = 27015;
const DEFAULT_DISPLAY_ORDER: i32 = 0;
const DEFAULT_IS_MAINTENANCE: bool = false;
const DEFAULT_PAGE: u64 = 1;
const DEFAULT_LIMIT: u64 = 20;

#[derive(Debug)]
pub enum ServersServiceError {
    NotFound(String),
    Conflict(String),
    BadRequest(String),
    BadGateway(String),
    Database(sqlx::Error),
}

impl From<sqlx::Error> for ServersServiceError {
    fn from(value: sqlx::Error) -> Self {
        Self::Database(value)
    }
}

#[derive(Clone)]
pub struct ServersService {
    db: MySqlPool,
    modes: ModesService,
}

impl ServersService {
    pub fn new(db: MySqlPool, modes: ModesService) -> Self {
        Self { db, modes }
    }

    pub async fn find_all(
        &self,
        query: &QueryServer,
        include_hidden: bool,
    ) -> Result<(Vec<ServerResponse>, PaginationMeta), ServersServiceError> {
        let page = match query.page {
            Some(value) => value,
            None => DEFAULT_PAGE,
        };
        let limit = match query.limit {
            Some(value) => value,
            None => DEFAULT_LIMIT,
        };
        let offset = (page - 1).saturating_mul(limit);

        if !include_hidden
            && matches!(
                query.visibility,
                Some(ServerVisibility::Hidden | ServerVisibility::Unlisted)
            )
        {
            return Ok((Vec::new(), build_pagination_meta(page, limit, 0)));
        }

        let effective_visibility = if include_hidden {
            query.visibility.map(ServerVisibility::as_str)
        } else {
            Some(ServerVisibility::Public.as_str())
        };

        let normalized_group_id =
            normalize_optional_string(query.group_id.clone()).map(|gid| canonicalize_uuid(&gid));
        let normalized_region =
            normalize_optional_string(query.region.clone()).map(|r| r.to_ascii_uppercase());
        let like_pattern = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", escape_like_pattern(s)));

        let filter = ServerListFilter {
            group_id: normalized_group_id.as_deref(),
            region: normalized_region.as_deref(),
            visibility: effective_visibility,
            is_maintenance: query.is_maintenance,
            like_pattern: like_pattern.as_deref(),
        };

        let (rows, total) = repo::find_paginated(&self.db, &filter, limit, offset).await?;
        let slug_map = self.modes.list_slug_map().await.map_err(|err| match err {
            crate::features::modes::service::ModesServiceError::Database(db_err) => {
                ServersServiceError::Database(db_err)
            }
            _ => ServersServiceError::BadGateway(String::from("Failed to load server groups")),
        })?;
        let data = rows
            .into_iter()
            .map(|row| map_row_with_slug(row, &slug_map))
            .collect();
        let meta = build_pagination_meta(page, limit, total);
        Ok((data, meta))
    }

    pub async fn find_by_group_slug(
        &self,
        slug_or_id: &str,
    ) -> Result<Vec<ServerResponse>, ServersServiceError> {
        let resolved =
            self.modes
                .resolve_id_and_slug(slug_or_id)
                .await
                .map_err(|err| match err {
                    crate::features::modes::service::ModesServiceError::Database(db_err) => {
                        ServersServiceError::Database(db_err)
                    }
                    _ => ServersServiceError::BadGateway(String::from(
                        "Failed to resolve server group",
                    )),
                })?;

        let Some((group_id, group_slug)) = resolved else {
            return Ok(Vec::new());
        };

        let rows = repo::find_public_by_group_id(&self.db, &group_id).await?;
        let slug_map = HashMap::from([(group_id, group_slug)]);
        Ok(rows
            .into_iter()
            .map(|row| map_row_with_slug(row, &slug_map))
            .collect())
    }

    pub async fn find_by_id(
        &self,
        id: &str,
        include_hidden: bool,
    ) -> Result<ServerResponse, ServersServiceError> {
        let canonical = canonicalize_uuid(id);
        let row = repo::find_by_id(&self.db, &canonical)
            .await?
            .ok_or_else(|| {
                ServersServiceError::NotFound(format!("Server with ID {canonical} not found."))
            })?;

        if !include_hidden && row.visibility == ServerVisibility::Hidden.as_str() {
            return Err(ServersServiceError::NotFound(format!(
                "Server with ID {canonical} not found."
            )));
        }

        self.hydrate_single_response(row).await
    }

    pub async fn find_all_for_game(&self) -> Result<Vec<ServerResponse>, ServersServiceError> {
        let rows = repo::find_all_for_game(&self.db).await?;
        let slug_map = self.modes.list_slug_map().await.map_err(|err| match err {
            crate::features::modes::service::ModesServiceError::Database(db_err) => {
                ServersServiceError::Database(db_err)
            }
            _ => ServersServiceError::BadGateway(String::from("Failed to load server groups")),
        })?;
        Ok(rows
            .into_iter()
            .map(|row| map_row_with_slug(row, &slug_map))
            .collect())
    }

    pub async fn list_catalog_rows(&self) -> Result<Vec<ServerRow>, ServersServiceError> {
        Ok(repo::find_all_for_game(&self.db).await?)
    }

    pub async fn find_by_address_and_port(
        &self,
        address: &str,
        port: u16,
    ) -> Result<Option<ServerRow>, ServersServiceError> {
        Ok(repo::find_by_address_port(&self.db, address, port).await?)
    }

    pub async fn create(
        &self,
        req: CreateServerRequest,
    ) -> Result<ServerResponse, ServersServiceError> {
        let address = req.address.trim().to_owned();
        let port = match req.port {
            Some(value) => value,
            None => DEFAULT_PORT,
        };

        if repo::find_id_by_address_port(&self.db, &address, port)
            .await?
            .is_some()
        {
            return Err(ServersServiceError::Conflict(format!(
                "Server with address {address}:{port} already exists."
            )));
        }

        let group_id = normalize_optional_string(req.group_id).map(|gid| canonicalize_uuid(&gid));
        if let Some(ref gid) = group_id
            && !self
                .modes
                .exists_by_id(gid)
                .await
                .map_err(|err| match err {
                    crate::features::modes::service::ModesServiceError::Database(db_err) => {
                        ServersServiceError::Database(db_err)
                    }
                    _ => ServersServiceError::BadGateway(String::from(
                        "Failed to verify server group",
                    )),
                })?
        {
            return Err(ServersServiceError::NotFound(format!(
                "Server group with ID {gid} not found."
            )));
        }

        let engine = match req.engine {
            Some(value) => value,
            None => ServerEngine::Source2,
        };
        let visibility = match req.visibility {
            Some(value) => value,
            None => ServerVisibility::Public,
        };
        let display_order = match req.display_order {
            Some(value) => value,
            None => DEFAULT_DISPLAY_ORDER,
        };
        let is_maintenance = match req.is_maintenance {
            Some(value) => value,
            None => DEFAULT_IS_MAINTENANCE,
        };

        let record = NewServerRecord {
            id: Uuid::new_v4().to_string(),
            name: req.name.trim().to_owned(),
            engine: engine.as_str().to_owned(),
            address: address.clone(),
            port,
            region: normalize_optional_string(req.region).map(|r| r.to_ascii_uppercase()),
            rcon_password: normalize_optional_rcon(req.rcon_password),
            group_id,
            visibility: visibility.as_str().to_owned(),
            display_order,
            is_maintenance,
        };

        match repo::insert(&self.db, &record).await {
            Ok(row) => self.hydrate_single_response(row).await,
            Err(err) if is_duplicate_key_error(&err) => Err(ServersServiceError::Conflict(
                format!("Server with address {address}:{port} already exists."),
            )),
            Err(err) if is_foreign_key_error(&err) => Err(ServersServiceError::NotFound(
                String::from("Referenced server group not found."),
            )),
            Err(err) => Err(ServersServiceError::Database(err)),
        }
    }

    #[allow(clippy::option_option)]
    async fn resolve_group_override(
        &self,
        group_id: Option<Option<String>>,
    ) -> Result<Option<Option<String>>, ServersServiceError> {
        let Some(inner) = group_id else {
            return Ok(None);
        };
        let normalized = normalize_optional_string(inner).map(|gid| canonicalize_uuid(&gid));
        if let Some(ref gid) = normalized
            && !self
                .modes
                .exists_by_id(gid)
                .await
                .map_err(|err| match err {
                    crate::features::modes::service::ModesServiceError::Database(db_err) => {
                        ServersServiceError::Database(db_err)
                    }
                    _ => ServersServiceError::BadGateway(String::from(
                        "Failed to verify server group",
                    )),
                })?
        {
            return Err(ServersServiceError::NotFound(format!(
                "Server group with ID {gid} not found."
            )));
        }
        Ok(Some(normalized))
    }

    pub async fn update(
        &self,
        id: &str,
        req: UpdateServerRequest,
    ) -> Result<ServerResponse, ServersServiceError> {
        let canonical = canonicalize_uuid(id);
        let next_group_id_override = self.resolve_group_override(req.group_id).await?;

        let mut tx = self.db.begin().await?;
        let (existing, current_rcon) = repo::find_by_id_for_update(&mut tx, &canonical)
            .await?
            .ok_or_else(|| {
                ServersServiceError::NotFound(format!("Server with ID {canonical} not found."))
            })?;

        let next_address = match req.address {
            Some(raw) => raw.trim().to_owned(),
            None => existing.address.clone(),
        };
        let next_port = match req.port {
            Some(value) => value,
            None => existing.port,
        };

        if (next_address != existing.address || next_port != existing.port)
            && let Some(conflict_id) =
                repo::find_id_by_address_port_in_conn(&mut tx, &next_address, next_port).await?
            && conflict_id != canonical
        {
            return Err(ServersServiceError::Conflict(format!(
                "Server with address {next_address}:{next_port} already exists."
            )));
        }

        let next_group_id = match next_group_id_override {
            Some(gid_opt) => gid_opt,
            None => existing.group_id,
        };

        let next_region = match req.region {
            None => existing.region,
            Some(inner) => normalize_optional_string(inner).map(|r| r.to_ascii_uppercase()),
        };

        let next_rcon = match req.rcon_password {
            None => current_rcon,
            Some(inner) => normalize_optional_rcon(inner),
        };

        let next_name = match req.name {
            Some(raw) => raw.trim().to_owned(),
            None => existing.name,
        };
        let next_engine = match req.engine {
            Some(value) => value.as_str().to_owned(),
            None => existing.engine,
        };
        let next_visibility = match req.visibility {
            Some(value) => value.as_str().to_owned(),
            None => existing.visibility,
        };
        let next_display_order = match req.display_order {
            Some(value) => value,
            None => existing.display_order,
        };
        let next_is_maintenance = match req.is_maintenance {
            Some(value) => value,
            None => existing.is_maintenance,
        };

        let record = UpdateServerRecord {
            name: next_name,
            engine: next_engine,
            address: next_address.clone(),
            port: next_port,
            region: next_region,
            rcon_password: next_rcon,
            group_id: next_group_id,
            visibility: next_visibility,
            display_order: next_display_order,
            is_maintenance: next_is_maintenance,
        };

        let updated = match repo::update_in_tx(&mut tx, &canonical, &record).await {
            Ok(row) => row,
            Err(err) if is_duplicate_key_error(&err) => {
                return Err(ServersServiceError::Conflict(format!(
                    "Server with address {next_address}:{next_port} already exists."
                )));
            }
            Err(err) if is_foreign_key_error(&err) => {
                return Err(ServersServiceError::NotFound(String::from(
                    "Referenced server group not found.",
                )));
            }
            Err(sqlx::Error::RowNotFound) => {
                return Err(ServersServiceError::NotFound(format!(
                    "Server with ID {canonical} not found."
                )));
            }
            Err(err) => return Err(ServersServiceError::Database(err)),
        };

        tx.commit().await?;
        self.hydrate_single_response(updated).await
    }

    pub async fn remove(&self, id: &str) -> Result<(), ServersServiceError> {
        let canonical = canonicalize_uuid(id);
        let affected = repo::delete_by_id(&self.db, &canonical).await?;
        if affected == 0 {
            return Err(ServersServiceError::NotFound(format!(
                "Server with ID {canonical} not found."
            )));
        }
        Ok(())
    }

    pub async fn toggle_maintenance(
        &self,
        id: &str,
    ) -> Result<ServerResponse, ServersServiceError> {
        let canonical = canonicalize_uuid(id);
        let row = match repo::toggle_maintenance(&self.db, &canonical).await {
            Ok(row) => row,
            Err(sqlx::Error::RowNotFound) => {
                return Err(ServersServiceError::NotFound(format!(
                    "Server with ID {canonical} not found."
                )));
            }
            Err(err) => return Err(ServersServiceError::Database(err)),
        };
        self.hydrate_single_response(row).await
    }

    pub async fn execute_rcon(
        &self,
        id: &str,
        command: &str,
    ) -> Result<RconExecutionResponse, ServersServiceError> {
        let canonical = canonicalize_uuid(id);
        let trimmed_cmd = command.trim().to_owned();
        let target = repo::find_rcon_target_by_id(&self.db, &canonical)
            .await?
            .ok_or_else(|| {
                ServersServiceError::NotFound(format!("Server with ID {canonical} not found."))
            })?;

        let password = target
            .rcon_password
            .filter(|p| !p.is_empty())
            .ok_or_else(|| {
                ServersServiceError::BadRequest(String::from(
                    "Server does not have an RCON password configured.",
                ))
            })?;

        let output =
            rcon::execute_rcon_command(&target.address, target.port, &password, &trimmed_cmd)
                .await
                .map_err(|err| match err {
                    RconError::BlockedTarget => ServersServiceError::BadRequest(String::from(
                        "RCON target IP address is not allowed.",
                    )),
                    RconError::CommandTooLarge => ServersServiceError::BadRequest(String::from(
                        "RCON command exceeds packet size limit.",
                    )),
                    RconError::AuthFailed => {
                        ServersServiceError::BadGateway(String::from("RCON authentication failed."))
                    }
                    RconError::Timeout => {
                        ServersServiceError::BadGateway(String::from("RCON connection timed out."))
                    }
                    RconError::DnsLookupFailed
                    | RconError::ConnectionFailed
                    | RconError::InvalidPacket => ServersServiceError::BadGateway(String::from(
                        "RCON command execution failed.",
                    )),
                })?;

        Ok(RconExecutionResponse {
            command: trimmed_cmd,
            output,
        })
    }

    async fn hydrate_single_response(
        &self,
        row: ServerRow,
    ) -> Result<ServerResponse, ServersServiceError> {
        let mode_slug = match row.group_id.as_deref() {
            Some(gid) => match self.modes.find_by_id(gid).await {
                Ok(mode) => Some(mode.slug),
                Err(crate::features::modes::service::ModesServiceError::Database(db_err)) => {
                    return Err(ServersServiceError::Database(db_err));
                }
                Err(_) => None,
            },
            None => None,
        };
        Ok(ServerResponse {
            id: row.id,
            name: row.name,
            engine: row.engine,
            address: row.address,
            port: row.port,
            region: row.region,
            mode_slug,
            group_id: row.group_id,
            visibility: row.visibility,
            display_order: row.display_order,
            is_maintenance: row.is_maintenance,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

fn normalize_optional_string(value: Option<String>) -> Option<String> {
    value.and_then(|raw| {
        let trimmed = raw.trim().to_owned();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    })
}

fn normalize_optional_rcon(value: Option<String>) -> Option<String> {
    value.filter(|raw| !raw.is_empty())
}

fn is_duplicate_key_error(err: &sqlx::Error) -> bool {
    err.as_database_error()
        .and_then(sqlx::error::DatabaseError::code)
        .is_some_and(|code| code == "1062")
}

fn is_foreign_key_error(err: &sqlx::Error) -> bool {
    err.as_database_error()
        .and_then(sqlx::error::DatabaseError::code)
        .is_some_and(|code| code == "1452")
}

fn build_pagination_meta(page: u64, limit: u64, total: u64) -> PaginationMeta {
    let total_pages = if total == 0 { 0 } else { total.div_ceil(limit) };
    PaginationMeta {
        page,
        limit,
        total,
        total_pages,
        has_next_page: page < total_pages,
        has_prev_page: page > 1,
    }
}

fn map_row_with_slug(row: ServerRow, slug_map: &HashMap<String, String>) -> ServerResponse {
    let mode_slug = row
        .group_id
        .as_deref()
        .and_then(|gid| slug_map.get(gid).cloned());
    ServerResponse {
        id: row.id,
        name: row.name,
        engine: row.engine,
        address: row.address,
        port: row.port,
        region: row.region,
        mode_slug,
        group_id: row.group_id,
        visibility: row.visibility,
        display_order: row.display_order,
        is_maintenance: row.is_maintenance,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::servers::dto::{has_no_control_chars, is_valid_server_address};

    #[test]
    fn server_address_validation_accepts_ip_and_domains_and_rejects_urls() {
        assert!(is_valid_server_address("lv1.7mau.vn"));
        assert!(is_valid_server_address("103.120.45.10"));
        assert!(is_valid_server_address("2001:db8::1"));
        assert!(!is_valid_server_address(""));
        assert!(!is_valid_server_address("http://lv1.7mau.vn"));
        assert!(!is_valid_server_address("lv1.7mau.vn:27015"));
        assert!(!is_valid_server_address("lv1.7mau.vn/path"));
        assert!(!is_valid_server_address("lv1 7mau.vn"));
        assert!(!is_valid_server_address("..lv1.7mau.vn"));
    }

    #[test]
    fn command_and_name_reject_control_characters() {
        assert!(has_no_control_chars("status"));
        assert!(has_no_control_chars("[LV] RETAKE #1"));
        assert!(!has_no_control_chars("status\nsv_cheats 1"));
        assert!(!has_no_control_chars("status\rquit"));
        assert!(!has_no_control_chars("status\0"));
    }

    #[test]
    fn update_request_distinguishes_omitted_vs_explicit_null_for_rcon_and_group() {
        let omitted: UpdateServerRequest = sonic_rs::from_str(r#"{"name":"Server 1"}"#).unwrap();
        assert!(omitted.rcon_password.is_none());
        assert!(omitted.group_id.is_none());

        let cleared: UpdateServerRequest =
            sonic_rs::from_str(r#"{"rconPassword":null,"groupId":null}"#).unwrap();
        assert_eq!(cleared.rcon_password, Some(None));
        assert_eq!(cleared.group_id, Some(None));
    }

    #[test]
    fn pagination_meta_computes_bounds_accurately() {
        let meta = build_pagination_meta(2, 20, 45);
        assert_eq!(meta.total_pages, 3);
        assert!(meta.has_prev_page);
        assert!(meta.has_next_page);

        let empty = build_pagination_meta(1, 20, 0);
        assert_eq!(empty.total_pages, 0);
        assert!(!empty.has_prev_page);
        assert!(!empty.has_next_page);
    }
}
