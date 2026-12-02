use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, FixedOffset, SecondsFormat, Utc};
use moka::future::Cache;
use sqlx::MySqlPool;
use uuid::Uuid;

use crate::features::admin_access::dto::{
    AdminGroupResponse, AdminResponse, CreateAdminGroupRequest, CreateAdminRequest,
    EffectiveAdminAccessResponse, QueryAdminDto, ServerAdminItem, ServerAdminSyncResponse,
    ServerGroupItem, UpdateAdminGroupRequest, UpdateAdminRequest,
};
use crate::features::admin_access::model::{AdminGroupRow, AdminRow};
use crate::features::admin_access::repo::{
    self, NewAdminGroupRecord, NewAdminRecord, UpdateAdminGroupRecord, UpdateAdminRecord,
};
use crate::infra::redis::RedisStore;
use crate::web::response::PaginationMeta;

const DEFAULT_IMMUNITY: u32 = 0;
const DEFAULT_PAGE: u64 = 1;
const DEFAULT_LIMIT: u64 = 20;
const DEFAULT_REVOKED_REASON: &str = "revoked";
const UTC7_OFFSET_SECONDS: i32 = 7 * 3600;
const ADMIN_EFFECTIVE_CACHE_PREFIX: &str = "admin:effective:";
const MYSQL_TIMESTAMP_MIN_SECS: i64 = 1;
const MYSQL_TIMESTAMP_MAX_SECS: i64 = 2_147_483_647;

#[derive(Debug)]
pub enum AdminAccessServiceError {
    NotFound(String),
    Conflict(String),
    BadRequest(String),
    Database(sqlx::Error),
}

impl From<sqlx::Error> for AdminAccessServiceError {
    fn from(value: sqlx::Error) -> Self {
        Self::Database(value)
    }
}

#[derive(Clone)]
pub struct AdminAccessService {
    db: MySqlPool,
    redis: RedisStore,
    l1_cache: Cache<String, Arc<String>>,
}

impl AdminAccessService {
    pub fn new(db: MySqlPool, redis: RedisStore, l1_cache: Cache<String, Arc<String>>) -> Self {
        Self {
            db,
            redis,
            l1_cache,
        }
    }

    async fn resolve_portal_identity(
        &self,
        steam_id64: &str,
    ) -> Result<(String, String), AdminAccessServiceError> {
        let trimmed = steam_id64.trim();
        let profile = repo::find_portal_steam_by_steam_id64(&self.db, trimmed)
            .await?
            .ok_or_else(|| {
                AdminAccessServiceError::NotFound(String::from("Linked Steam profile not found"))
            })?;

        let user = repo::find_portal_user_by_id(&self.db, &profile.user_id).await?;
        let is_active = match user {
            Some(ref u) => u.banned != Some(true) && u.status.as_deref() == Some("active"),
            None => false,
        };
        if !is_active {
            return Err(AdminAccessServiceError::Conflict(String::from(
                "Portal user is not active",
            )));
        }

        Ok((profile.user_id, profile.steam_id_64))
    }

    pub async fn create_admin(
        &self,
        req: CreateAdminRequest,
    ) -> Result<AdminResponse, AdminAccessServiceError> {
        let (portal_user_id, steam_id64) = self.resolve_portal_identity(&req.steam_id64).await?;

        if repo::find_admin_by_steam_or_portal_user(&self.db, &steam_id64, &portal_user_id)
            .await?
            .is_some()
        {
            return Err(AdminAccessServiceError::Conflict(String::from(
                "Admin identity already exists",
            )));
        }

        let group = match normalize_optional_string(req.group_id) {
            Some(gid) => {
                let canonical_gid = canonicalize_uuid(&gid);
                let found = repo::find_group_by_id_or_slug(
                    &self.db,
                    &canonical_gid,
                    &gid.to_ascii_lowercase(),
                )
                .await?
                .ok_or_else(|| {
                    AdminAccessServiceError::NotFound(String::from("Admin group not found"))
                })?;
                Some(found)
            }
            None => None,
        };

        let expires_at = parse_optional_datetime(req.expires_at)?;
        let immunity = match req.immunity {
            Some(value) => value,
            None => DEFAULT_IMMUNITY,
        };

        let record = NewAdminRecord {
            id: Uuid::new_v4().to_string(),
            portal_user_id: portal_user_id.clone(),
            steam_id64,
            name: req.name.trim().to_owned(),
            permissions: unique_clean_values(&req.permissions),
            server_scopes: unique_clean_values(&req.server_scopes),
            immunity,
            group_id: group.as_ref().map(|g| g.id.clone()),
            expires_at,
        };

        let inserted = match repo::insert_admin(&self.db, &record).await {
            Ok(row) => row,
            Err(err) if is_duplicate_key_error(&err) => {
                return Err(AdminAccessServiceError::Conflict(String::from(
                    "Admin identity already exists",
                )));
            }
            Err(err) if is_foreign_key_error(&err) => {
                return Err(AdminAccessServiceError::NotFound(String::from(
                    "Admin group not found",
                )));
            }
            Err(err) => return Err(AdminAccessServiceError::Database(err)),
        };

        self.invalidate_user_effective_cache(&portal_user_id).await;
        Ok(map_admin_response(inserted, group.map(map_group_response)))
    }

    pub async fn update_admin(
        &self,
        steam_id64: &str,
        req: UpdateAdminRequest,
    ) -> Result<AdminResponse, AdminAccessServiceError> {
        let trimmed_steam = steam_id64.trim();

        let next_group_opt = match req.group_id {
            None => None,
            Some(inner) => match normalize_optional_string(inner) {
                Some(gid) => {
                    let canonical_gid = canonicalize_uuid(&gid);
                    let found = repo::find_group_by_id_or_slug(
                        &self.db,
                        &canonical_gid,
                        &gid.to_ascii_lowercase(),
                    )
                    .await?
                    .ok_or_else(|| {
                        AdminAccessServiceError::NotFound(String::from("Admin group not found"))
                    })?;
                    Some(Some(found))
                }
                None => Some(None),
            },
        };

        let parsed_expires_override = match req.expires_at {
            None => None,
            Some(inner) => Some(parse_optional_datetime(inner)?),
        };

        let mut tx = self.db.begin().await?;
        let existing = repo::find_admin_by_steam_for_update(&mut tx, trimmed_steam)
            .await?
            .ok_or_else(|| AdminAccessServiceError::NotFound(String::from("Admin not found")))?;

        let next_name = match req.name {
            Some(raw) => raw.trim().to_owned(),
            None => existing.name,
        };
        let next_permissions = match req.permissions {
            Some(list) => unique_clean_values(&list),
            None => existing.permissions.0,
        };
        let next_server_scopes = match req.server_scopes {
            Some(list) => unique_clean_values(&list),
            None => existing.server_scopes.0,
        };
        let next_immunity = match req.immunity {
            Some(value) => value,
            None => existing.immunity,
        };
        let next_group_id = match &next_group_opt {
            None => existing.group_id,
            Some(Some(group)) => Some(group.id.clone()),
            Some(None) => None,
        };

        let (next_expires_at, next_revoked_at, next_revoked_reason) = match parsed_expires_override
        {
            None => (
                existing.expires_at,
                existing.revoked_at,
                existing.revoked_reason,
            ),
            Some(Some(dt)) => (Some(dt), None, None),
            Some(None) => (None, existing.revoked_at, existing.revoked_reason),
        };

        let record = UpdateAdminRecord {
            name: next_name,
            permissions: next_permissions,
            server_scopes: next_server_scopes,
            immunity: next_immunity,
            group_id: next_group_id.clone(),
            expires_at: next_expires_at,
            revoked_at: next_revoked_at,
            revoked_reason: next_revoked_reason,
        };

        let updated = match repo::update_admin_in_tx(&mut tx, &existing.id, &record).await {
            Ok(row) => row,
            Err(err) if is_foreign_key_error(&err) => {
                return Err(AdminAccessServiceError::NotFound(String::from(
                    "Admin group not found",
                )));
            }
            Err(sqlx::Error::RowNotFound) => {
                return Err(AdminAccessServiceError::NotFound(String::from(
                    "Admin not found",
                )));
            }
            Err(err) => return Err(AdminAccessServiceError::Database(err)),
        };

        tx.commit().await?;

        self.invalidate_admin_effective_cache(&updated).await;

        let group = match updated.group_id.as_deref() {
            Some(gid) => repo::find_group_by_id(&self.db, gid)
                .await?
                .map(map_group_response),
            None => None,
        };

        Ok(map_admin_response(updated, group))
    }

    pub async fn revoke_admin(&self, steam_id64: &str) -> Result<(), AdminAccessServiceError> {
        let trimmed = steam_id64.trim();
        let mut tx = self.db.begin().await?;
        let existing = repo::find_admin_by_steam_for_update(&mut tx, trimmed)
            .await?
            .ok_or_else(|| AdminAccessServiceError::NotFound(String::from("Admin not found")))?;

        repo::revoke_admin_in_tx(&mut tx, &existing.id, Utc::now(), DEFAULT_REVOKED_REASON).await?;
        tx.commit().await?;

        self.invalidate_admin_effective_cache(&existing).await;
        Ok(())
    }

    pub async fn get_admin(
        &self,
        steam_id64: &str,
    ) -> Result<AdminResponse, AdminAccessServiceError> {
        let trimmed = steam_id64.trim();
        let admin = repo::find_admin_by_steam_id64(&self.db, trimmed)
            .await?
            .ok_or_else(|| AdminAccessServiceError::NotFound(String::from("Admin not found")))?;

        let group = match admin.group_id.as_deref() {
            Some(gid) => repo::find_group_by_id(&self.db, gid)
                .await?
                .map(map_group_response),
            None => None,
        };

        Ok(map_admin_response(admin, group))
    }

    pub async fn list_admins(
        &self,
        query: &QueryAdminDto,
    ) -> Result<(Vec<AdminResponse>, PaginationMeta), AdminAccessServiceError> {
        let page = match query.page {
            Some(value) => value,
            None => DEFAULT_PAGE,
        };
        let limit = match query.limit {
            Some(value) => value,
            None => DEFAULT_LIMIT,
        };
        let offset = (page - 1).saturating_mul(limit);

        let like_pattern = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", escape_like_pattern(s)));

        let (rows, total) =
            repo::find_admins_paginated(&self.db, like_pattern.as_deref(), limit, offset).await?;
        let group_map = self.load_group_map().await?;
        let data = rows
            .into_iter()
            .map(|admin| {
                let group = admin
                    .group_id
                    .as_deref()
                    .and_then(|gid| group_map.get(gid).cloned().map(map_group_response));
                map_admin_response(admin, group)
            })
            .collect();
        let meta = build_pagination_meta(page, limit, total);
        Ok((data, meta))
    }

    pub async fn create_group(
        &self,
        req: CreateAdminGroupRequest,
    ) -> Result<AdminGroupResponse, AdminAccessServiceError> {
        let slug = req.slug.trim().to_ascii_lowercase();
        if repo::find_group_by_slug(&self.db, &slug).await?.is_some() {
            return Err(AdminAccessServiceError::Conflict(String::from(
                "Admin group slug already exists",
            )));
        }

        let immunity = match req.immunity {
            Some(value) => value,
            None => DEFAULT_IMMUNITY,
        };

        let record = NewAdminGroupRecord {
            id: Uuid::new_v4().to_string(),
            name: req.name.trim().to_owned(),
            slug,
            permissions: unique_clean_values(&req.permissions),
            server_scopes: unique_clean_values(&req.server_scopes),
            immunity,
        };

        match repo::insert_group(&self.db, &record).await {
            Ok(row) => Ok(map_group_response(row)),
            Err(err) if is_duplicate_key_error(&err) => Err(AdminAccessServiceError::Conflict(
                String::from("Admin group slug already exists"),
            )),
            Err(err) => Err(AdminAccessServiceError::Database(err)),
        }
    }

    pub async fn update_group(
        &self,
        identifier: &str,
        req: UpdateAdminGroupRequest,
    ) -> Result<AdminGroupResponse, AdminAccessServiceError> {
        let canonical_id = canonicalize_uuid(identifier);
        let slug_lookup = identifier.trim().to_ascii_lowercase();

        let mut tx = self.db.begin().await?;
        let existing =
            repo::find_group_by_id_or_slug_for_update(&mut tx, &canonical_id, &slug_lookup)
                .await?
                .ok_or_else(|| {
                    AdminAccessServiceError::NotFound(String::from("Admin group not found"))
                })?;

        let next_slug = match req.slug {
            Some(raw) => raw.trim().to_ascii_lowercase(),
            None => existing.slug.clone(),
        };

        if next_slug != existing.slug
            && repo::find_group_by_slug_in_conn(&mut tx, &next_slug)
                .await?
                .is_some()
        {
            return Err(AdminAccessServiceError::Conflict(String::from(
                "Admin group slug already exists",
            )));
        }

        let next_name = match req.name {
            Some(raw) => raw.trim().to_owned(),
            None => existing.name,
        };
        let next_permissions = match req.permissions {
            Some(list) => unique_clean_values(&list),
            None => existing.permissions.0,
        };
        let next_server_scopes = match req.server_scopes {
            Some(list) => unique_clean_values(&list),
            None => existing.server_scopes.0,
        };
        let next_immunity = match req.immunity {
            Some(value) => value,
            None => existing.immunity,
        };

        let record = UpdateAdminGroupRecord {
            name: next_name,
            slug: next_slug,
            permissions: next_permissions,
            server_scopes: next_server_scopes,
            immunity: next_immunity,
        };

        let updated = match repo::update_group_in_tx(&mut tx, &existing.id, &record).await {
            Ok(row) => row,
            Err(err) if is_duplicate_key_error(&err) => {
                return Err(AdminAccessServiceError::Conflict(String::from(
                    "Admin group slug already exists",
                )));
            }
            Err(sqlx::Error::RowNotFound) => {
                return Err(AdminAccessServiceError::NotFound(String::from(
                    "Admin group not found",
                )));
            }
            Err(err) => return Err(AdminAccessServiceError::Database(err)),
        };

        tx.commit().await?;

        self.invalidate_group_members_cache(&existing.id).await;
        Ok(map_group_response(updated))
    }

    pub async fn delete_group(&self, identifier: &str) -> Result<(), AdminAccessServiceError> {
        let canonical_id = canonicalize_uuid(identifier);
        let slug_lookup = identifier.trim().to_ascii_lowercase();

        let mut tx = self.db.begin().await?;
        let existing =
            repo::find_group_by_id_or_slug_for_update(&mut tx, &canonical_id, &slug_lookup)
                .await?
                .ok_or_else(|| {
                    AdminAccessServiceError::NotFound(String::from("Admin group not found"))
                })?;

        let user_ids = repo::find_group_portal_user_ids_in_conn(&mut tx, &existing.id).await?;
        let affected = repo::delete_group_in_tx(&mut tx, &existing.id).await?;
        if affected == 0 {
            return Err(AdminAccessServiceError::NotFound(String::from(
                "Admin group not found",
            )));
        }

        tx.commit().await?;
        self.invalidate_user_list_effective_cache(&user_ids).await;
        Ok(())
    }

    pub async fn get_group(
        &self,
        identifier: &str,
    ) -> Result<AdminGroupResponse, AdminAccessServiceError> {
        let canonical_id = canonicalize_uuid(identifier);
        let slug_lookup = identifier.trim().to_ascii_lowercase();
        let row = repo::find_group_by_id_or_slug(&self.db, &canonical_id, &slug_lookup)
            .await?
            .ok_or_else(|| {
                AdminAccessServiceError::NotFound(String::from("Admin group not found"))
            })?;
        Ok(map_group_response(row))
    }

    pub async fn list_groups(
        &self,
        query: &QueryAdminDto,
    ) -> Result<(Vec<AdminGroupResponse>, PaginationMeta), AdminAccessServiceError> {
        let page = match query.page {
            Some(value) => value,
            None => DEFAULT_PAGE,
        };
        let limit = match query.limit {
            Some(value) => value,
            None => DEFAULT_LIMIT,
        };
        let offset = (page - 1).saturating_mul(limit);

        let like_pattern = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", escape_like_pattern(s)));

        let (rows, total) =
            repo::find_groups_paginated(&self.db, like_pattern.as_deref(), limit, offset).await?;
        let data = rows.into_iter().map(map_group_response).collect();
        let meta = build_pagination_meta(page, limit, total);
        Ok((data, meta))
    }

    pub async fn get_effective_access(
        &self,
        steam_id64: &str,
    ) -> Result<Option<EffectiveAdminAccessResponse>, AdminAccessServiceError> {
        let (user_id, canonical_steam) = self.resolve_portal_identity(steam_id64).await?;
        let admin_opt =
            repo::find_admin_by_steam_or_portal_user(&self.db, &canonical_steam, &user_id).await?;
        let Some(admin) = admin_opt else {
            return Ok(None);
        };

        let now = Utc::now();
        if admin.revoked_at.is_some() || admin.expires_at.is_some_and(|exp| exp <= now) {
            return Ok(None);
        }

        if admin.portal_user_id.is_none() {
            repo::backfill_admin_portal_user_id(&self.db, &admin.id, &user_id).await?;
        }

        let group = match admin.group_id.as_deref() {
            Some(gid) => repo::find_group_by_id(&self.db, gid).await?,
            None => None,
        };

        Ok(Some(build_effective_access(
            &canonical_steam,
            &admin,
            group.as_ref(),
        )))
    }

    pub async fn sync_for_game_server(
        &self,
    ) -> Result<ServerAdminSyncResponse, AdminAccessServiceError> {
        let now = Utc::now();
        let admins = repo::find_active_admins(&self.db, now).await?;
        let groups = repo::find_all_groups_ordered(&self.db).await?;

        let group_map: HashMap<String, AdminGroupRow> =
            groups.iter().cloned().map(|g| (g.id.clone(), g)).collect();

        let mapped_admins = admins
            .iter()
            .map(|admin| {
                let group_name = admin
                    .group_id
                    .as_deref()
                    .and_then(|gid| group_map.get(gid))
                    .map(|g| g.name.as_str());
                build_server_admin_item(admin, group_name)
            })
            .collect();

        let mapped_groups = groups.iter().map(map_server_group_item).collect();

        Ok(ServerAdminSyncResponse {
            admins: mapped_admins,
            groups: mapped_groups,
        })
    }

    pub async fn get_groups_for_game_server(
        &self,
    ) -> Result<Vec<ServerGroupItem>, AdminAccessServiceError> {
        let groups = repo::find_all_groups_ordered(&self.db).await?;
        Ok(groups.iter().map(map_server_group_item).collect())
    }

    pub async fn check_admin_for_game_server(
        &self,
        steam_id64: &str,
    ) -> Result<Option<ServerAdminItem>, AdminAccessServiceError> {
        let trimmed = steam_id64.trim();
        let now = Utc::now();
        let Some(admin) = repo::find_active_admin_by_steam_id64(&self.db, trimmed, now).await?
        else {
            return Ok(None);
        };

        let group_name = match admin.group_id.as_deref() {
            Some(gid) => repo::find_group_by_id(&self.db, gid).await?.map(|g| g.name),
            None => None,
        };

        Ok(Some(build_server_admin_item(&admin, group_name.as_deref())))
    }

    async fn load_group_map(&self) -> Result<HashMap<String, AdminGroupRow>, sqlx::Error> {
        let groups = repo::find_all_groups_ordered(&self.db).await?;
        Ok(groups.into_iter().map(|g| (g.id.clone(), g)).collect())
    }

    async fn invalidate_user_effective_cache(&self, user_id: &str) {
        let key = format!("{ADMIN_EFFECTIVE_CACHE_PREFIX}{user_id}");
        self.redis.del_keys(std::slice::from_ref(&key)).await;
        self.l1_cache.invalidate(&key).await;
    }

    async fn invalidate_admin_effective_cache(&self, admin: &AdminRow) {
        if let Some(ref uid) = admin.portal_user_id {
            self.invalidate_user_effective_cache(uid).await;
            return;
        }
        if let Ok(Some(profile)) =
            repo::find_portal_steam_by_steam_id64(&self.db, &admin.steam_id64).await
        {
            self.invalidate_user_effective_cache(&profile.user_id).await;
        }
    }

    async fn invalidate_group_members_cache(&self, group_id: &str) {
        if let Ok(user_ids) = repo::find_group_portal_user_ids(&self.db, group_id).await {
            self.invalidate_user_list_effective_cache(&user_ids).await;
        } else {
            let keys = self
                .redis
                .scan_keys(&format!("{ADMIN_EFFECTIVE_CACHE_PREFIX}*"))
                .await;
            self.redis.del_keys(&keys).await;
            self.l1_cache.invalidate_all();
        }
    }

    async fn invalidate_user_list_effective_cache(&self, user_ids: &[String]) {
        if user_ids.is_empty() {
            return;
        }
        let keys: Vec<String> = user_ids
            .iter()
            .map(|uid| format!("{ADMIN_EFFECTIVE_CACHE_PREFIX}{uid}"))
            .collect();
        self.redis.del_keys(&keys).await;
        for key in &keys {
            self.l1_cache.invalidate(key).await;
        }
    }
}

pub fn unique_clean_values(values: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(values.len());
    for raw in values {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_owned()) {
            out.push(trimmed.to_owned());
        }
    }
    out
}

pub fn build_effective_access(
    steam_id64: &str,
    admin: &AdminRow,
    group: Option<&AdminGroupRow>,
) -> EffectiveAdminAccessResponse {
    if let Some(g) = group {
        EffectiveAdminAccessResponse {
            steam_id64: steam_id64.to_owned(),
            source: "group",
            permissions: g.permissions.0.clone(),
            server_scopes: g.server_scopes.0.clone(),
            immunity: g.immunity,
            expires_at: admin.expires_at,
            group_id: Some(g.id.clone()),
        }
    } else {
        EffectiveAdminAccessResponse {
            steam_id64: steam_id64.to_owned(),
            source: "direct",
            permissions: admin.permissions.0.clone(),
            server_scopes: admin.server_scopes.0.clone(),
            immunity: admin.immunity,
            expires_at: admin.expires_at,
            group_id: None,
        }
    }
}

pub fn build_server_admin_item(admin: &AdminRow, group_name: Option<&str>) -> ServerAdminItem {
    let groups = match group_name.filter(|name| !name.is_empty()) {
        Some(name) => vec![name.to_owned()],
        None => Vec::new(),
    };
    ServerAdminItem {
        steam_id64: admin.steam_id64.clone(),
        name: admin.name.clone(),
        immunity: admin.immunity,
        permissions: admin.permissions.0.clone(),
        groups,
        servers: admin.server_scopes.0.clone(),
        expires_at: admin.expires_at.map(|dt| dt.timestamp()),
        expires_at_utc7: admin.expires_at.map(format_utc7),
        expires_at_iso: admin
            .expires_at
            .map(|dt| dt.to_rfc3339_opts(SecondsFormat::Millis, true)),
    }
}

fn map_server_group_item(group: &AdminGroupRow) -> ServerGroupItem {
    ServerGroupItem {
        name: group.name.clone(),
        immunity: group.immunity,
        permissions: group.permissions.0.clone(),
        servers: group.server_scopes.0.clone(),
    }
}

fn parse_optional_datetime(
    raw: Option<String>,
) -> Result<Option<DateTime<Utc>>, AdminAccessServiceError> {
    match normalize_optional_string(raw) {
        Some(ts) => {
            let parsed = DateTime::parse_from_rfc3339(&ts)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|_| {
                    AdminAccessServiceError::BadRequest(String::from("Invalid expiresAt timestamp"))
                })?;
            let secs = parsed.timestamp();
            if !(MYSQL_TIMESTAMP_MIN_SECS..=MYSQL_TIMESTAMP_MAX_SECS).contains(&secs) {
                return Err(AdminAccessServiceError::BadRequest(String::from(
                    "expiresAt exceeds supported timestamp range",
                )));
            }
            Ok(Some(parsed))
        }
        None => Ok(None),
    }
}

fn canonicalize_uuid(raw: &str) -> String {
    match Uuid::parse_str(raw.trim()) {
        Ok(parsed) => parsed.hyphenated().to_string(),
        Err(_) => raw.trim().to_owned(),
    }
}

fn escape_like_pattern(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            _ => escaped.push(ch),
        }
    }
    escaped
}

fn format_utc7(dt: DateTime<Utc>) -> String {
    let offset = FixedOffset::east_opt(UTC7_OFFSET_SECONDS).expect("valid UTC+7 offset");
    dt.with_timezone(&offset)
        .format("%Y-%m-%d %H:%M:%S")
        .to_string()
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

fn map_group_response(row: AdminGroupRow) -> AdminGroupResponse {
    AdminGroupResponse {
        id: row.id,
        name: row.name,
        slug: row.slug,
        permissions: row.permissions.0,
        server_scopes: row.server_scopes.0,
        immunity: row.immunity,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

fn map_admin_response(row: AdminRow, group: Option<AdminGroupResponse>) -> AdminResponse {
    AdminResponse {
        id: row.id,
        portal_user_id: row.portal_user_id,
        steam_id64: row.steam_id64,
        name: row.name,
        permissions: row.permissions.0,
        server_scopes: row.server_scopes.0,
        immunity: row.immunity,
        group_id: row.group_id,
        group,
        expires_at: row.expires_at,
        revoked_at: row.revoked_at,
        revoked_reason: row.revoked_reason,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use sqlx::types::Json;

    use super::*;

    fn sample_group() -> AdminGroupRow {
        let now = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        AdminGroupRow {
            id: String::from("grp-1"),
            name: String::from("Moderators"),
            slug: String::from("moderator"),
            permissions: Json(vec![String::from("admin.ban")]),
            server_scopes: Json(vec![String::from("server-group:retake")]),
            immunity: 50,
            created_at: now,
            updated_at: now,
        }
    }

    fn sample_admin(expires_at: Option<DateTime<Utc>>) -> AdminRow {
        let now = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        AdminRow {
            id: String::from("adm-1"),
            portal_user_id: Some(String::from("usr-1")),
            steam_id64: String::from("76561198000000001"),
            name: String::from("AdminOne"),
            permissions: Json(vec![String::from("admin.kick")]),
            server_scopes: Json(vec![String::from("*")]),
            immunity: 20,
            group_id: Some(String::from("grp-1")),
            expires_at,
            revoked_at: None,
            revoked_reason: None,
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn unique_clean_values_trims_filters_empty_and_preserves_order() {
        let input = vec![
            String::from(" admin.ban "),
            String::new(),
            String::from("  "),
            String::from("admin.kick"),
            String::from("admin.ban"),
        ];
        assert_eq!(unique_clean_values(&input), vec!["admin.ban", "admin.kick"]);
    }

    #[test]
    fn effective_access_prefers_group_over_direct_when_group_present() {
        let admin = sample_admin(None);
        let group = sample_group();

        let from_group = build_effective_access("76561198000000001", &admin, Some(&group));
        assert_eq!(from_group.source, "group");
        assert_eq!(from_group.immunity, 50);
        assert_eq!(from_group.permissions, vec!["admin.ban"]);
        assert_eq!(from_group.group_id.as_deref(), Some("grp-1"));

        let direct = build_effective_access("76561198000000001", &admin, None);
        assert_eq!(direct.source, "direct");
        assert_eq!(direct.immunity, 20);
        assert_eq!(direct.permissions, vec!["admin.kick"]);
        assert!(direct.group_id.is_none());
    }

    #[test]
    fn build_server_admin_item_formats_timestamps_and_groups() {
        let exp = Utc.with_ymd_and_hms(2026, 12, 1, 18, 30, 0).unwrap();
        let admin = sample_admin(Some(exp));
        let item = build_server_admin_item(&admin, Some("Moderators"));

        assert_eq!(item.groups, vec!["Moderators"]);
        assert_eq!(item.expires_at, Some(exp.timestamp()));
        assert_eq!(item.expires_at_utc7.as_deref(), Some("2026-12-02 01:30:00"));
        assert_eq!(
            item.expires_at_iso.as_deref(),
            Some("2026-12-01T18:30:00.000Z")
        );
    }

    #[test]
    fn update_admin_request_distinguishes_omitted_vs_explicit_null() {
        let omitted: UpdateAdminRequest = sonic_rs::from_str(r#"{"name":"Admin"}"#).unwrap();
        assert!(omitted.group_id.is_none());
        assert!(omitted.expires_at.is_none());

        let cleared: UpdateAdminRequest =
            sonic_rs::from_str(r#"{"groupId":null,"expiresAt":null}"#).unwrap();
        assert_eq!(cleared.group_id, Some(None));
        assert_eq!(cleared.expires_at, Some(None));
    }
}
