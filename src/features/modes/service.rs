use std::collections::HashMap;

use sqlx::MySqlPool;
use uuid::Uuid;

use crate::features::modes::dto::{
    CreateServerGroupRequest, QueryServerGroup, ServerGroupResponse, UpdateServerGroupRequest,
};
use crate::features::modes::model::ServerGroupRow;
use crate::features::modes::repo::{self, NewServerGroupRecord, UpdateServerGroupRecord};

const DEFAULT_DISPLAY_ORDER: i32 = 0;
const DEFAULT_IS_ACTIVE: bool = true;

#[derive(Debug)]
pub enum ModesServiceError {
    NotFound(String),
    SlugConflict(String),
    Database(sqlx::Error),
}

impl From<sqlx::Error> for ModesServiceError {
    fn from(value: sqlx::Error) -> Self {
        Self::Database(value)
    }
}

#[derive(Clone)]
pub struct ModesService {
    db: MySqlPool,
}

impl ModesService {
    pub fn new(db: MySqlPool) -> Self {
        Self { db }
    }

    pub async fn find_all(
        &self,
        query: &QueryServerGroup,
    ) -> Result<Vec<ServerGroupResponse>, ModesServiceError> {
        let like_pattern = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", escape_like_pattern(s)));

        let rows = repo::find_all(&self.db, query.is_active, like_pattern.as_deref()).await?;
        Ok(rows.into_iter().map(map_row_to_response).collect())
    }

    pub async fn find_by_id(&self, id: &str) -> Result<ServerGroupResponse, ModesServiceError> {
        let canonical = canonicalize_uuid(id);
        let row = repo::find_by_id(&self.db, &canonical)
            .await?
            .ok_or_else(|| {
                ModesServiceError::NotFound(format!(
                    "Server group with ID \"{canonical}\" not found"
                ))
            })?;
        Ok(map_row_to_response(row))
    }

    pub async fn exists_by_id(&self, id: &str) -> Result<bool, ModesServiceError> {
        let canonical = canonicalize_uuid(id);
        Ok(repo::find_by_id(&self.db, &canonical).await?.is_some())
    }

    pub async fn resolve_id_and_slug(
        &self,
        slug_or_id: &str,
    ) -> Result<Option<(String, String)>, ModesServiceError> {
        let normalized = match uuid::Uuid::parse_str(slug_or_id.trim()) {
            Ok(parsed) => parsed.hyphenated().to_string(),
            Err(_) => slug_or_id.trim().to_owned(),
        };
        let found = repo::find_by_id_or_slug(&self.db, &normalized).await?;
        Ok(found.map(|row| (row.id, row.slug)))
    }

    pub async fn list_slug_map(&self) -> Result<HashMap<String, String>, ModesServiceError> {
        let pairs = repo::find_all_id_and_slug(&self.db).await?;
        Ok(pairs.into_iter().collect())
    }

    pub async fn create(
        &self,
        req: CreateServerGroupRequest,
    ) -> Result<ServerGroupResponse, ModesServiceError> {
        let slug = req.slug.trim().to_owned();
        if repo::find_by_slug(&self.db, &slug).await?.is_some() {
            return Err(ModesServiceError::SlugConflict(format!(
                "Server group with slug \"{slug}\" already exists"
            )));
        }

        let display_order = match req.display_order {
            Some(value) => value,
            None => DEFAULT_DISPLAY_ORDER,
        };
        let is_active = match req.is_active {
            Some(value) => value,
            None => DEFAULT_IS_ACTIVE,
        };

        let record = NewServerGroupRecord {
            id: Uuid::new_v4().to_string(),
            name: req.name.trim().to_owned(),
            slug: slug.clone(),
            description: normalize_optional_string(req.description),
            short_description: normalize_optional_string(req.short_description),
            image_url: normalize_optional_string(req.image_url),
            icon_url: normalize_optional_string(req.icon_url),
            display_order,
            is_active,
        };

        match repo::insert(&self.db, &record).await {
            Ok(row) => Ok(map_row_to_response(row)),
            Err(err) if is_duplicate_key_error(&err) => Err(ModesServiceError::SlugConflict(
                format!("Server group with slug \"{slug}\" already exists"),
            )),
            Err(err) => Err(ModesServiceError::Database(err)),
        }
    }

    pub async fn update(
        &self,
        id: &str,
        req: UpdateServerGroupRequest,
    ) -> Result<ServerGroupResponse, ModesServiceError> {
        let canonical = canonicalize_uuid(id);
        let mut tx = self.db.begin().await?;

        let existing = repo::find_by_id_for_update(&mut tx, &canonical)
            .await?
            .ok_or_else(|| {
                ModesServiceError::NotFound(format!(
                    "Server group with ID \"{canonical}\" not found"
                ))
            })?;

        let next_slug = match req.slug {
            Some(raw) => raw.trim().to_owned(),
            None => existing.slug.clone(),
        };

        if next_slug != existing.slug
            && repo::find_by_slug_in_conn(&mut tx, &next_slug)
                .await?
                .is_some()
        {
            return Err(ModesServiceError::SlugConflict(format!(
                "Server group with slug \"{next_slug}\" already exists"
            )));
        }

        let next_name = match req.name {
            Some(raw) => raw.trim().to_owned(),
            None => existing.name,
        };
        let next_description = apply_patch_string(req.description, existing.description);
        let next_short_description =
            apply_patch_string(req.short_description, existing.short_description);
        let next_image_url = apply_patch_string(req.image_url, existing.image_url);
        let next_icon_url = apply_patch_string(req.icon_url, existing.icon_url);
        let next_display_order = match req.display_order {
            Some(value) => value,
            None => existing.display_order,
        };
        let next_is_active = match req.is_active {
            Some(value) => value,
            None => existing.is_active,
        };

        let record = UpdateServerGroupRecord {
            name: next_name,
            slug: next_slug.clone(),
            description: next_description,
            short_description: next_short_description,
            image_url: next_image_url,
            icon_url: next_icon_url,
            display_order: next_display_order,
            is_active: next_is_active,
        };

        let updated = match repo::update_in_tx(&mut tx, &canonical, &record).await {
            Ok(row) => row,
            Err(err) if is_duplicate_key_error(&err) => {
                return Err(ModesServiceError::SlugConflict(format!(
                    "Server group with slug \"{next_slug}\" already exists"
                )));
            }
            Err(sqlx::Error::RowNotFound) => {
                return Err(ModesServiceError::NotFound(format!(
                    "Server group with ID \"{canonical}\" not found"
                )));
            }
            Err(err) => return Err(ModesServiceError::Database(err)),
        };

        tx.commit().await?;
        Ok(map_row_to_response(updated))
    }

    pub async fn remove(&self, id: &str) -> Result<(), ModesServiceError> {
        let canonical = canonicalize_uuid(id);
        let affected = repo::delete_by_id(&self.db, &canonical).await?;
        if affected == 0 {
            return Err(ModesServiceError::NotFound(format!(
                "Server group with ID \"{canonical}\" not found"
            )));
        }
        Ok(())
    }
}

pub fn canonicalize_uuid(raw: &str) -> String {
    match Uuid::parse_str(raw.trim()) {
        Ok(parsed) => parsed.hyphenated().to_string(),
        Err(_) => raw.trim().to_owned(),
    }
}

pub fn escape_like_pattern(input: &str) -> String {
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

#[allow(clippy::option_option)]
fn apply_patch_string(patch: Option<Option<String>>, current: Option<String>) -> Option<String> {
    match patch {
        None => current,
        Some(inner) => normalize_optional_string(inner),
    }
}

fn is_duplicate_key_error(err: &sqlx::Error) -> bool {
    err.as_database_error()
        .and_then(sqlx::error::DatabaseError::code)
        .is_some_and(|code| code == "1062")
}

fn map_row_to_response(row: ServerGroupRow) -> ServerGroupResponse {
    ServerGroupResponse {
        id: row.id,
        name: row.name,
        slug: row.slug,
        description: row.description,
        short_description: row.short_description,
        image_url: row.image_url,
        icon_url: row.icon_url,
        display_order: row.display_order,
        is_active: row.is_active,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::modes::dto::{is_safe_image_url, is_valid_slug};

    #[test]
    fn slug_validation_accepts_kebab_case_and_rejects_invalid() {
        assert!(is_valid_slug("retake"));
        assert!(is_valid_slug("arena-1v1"));
        assert!(is_valid_slug("dm-hs-only-2"));
        assert!(!is_valid_slug(""));
        assert!(!is_valid_slug("Retake"));
        assert!(!is_valid_slug("-retake"));
        assert!(!is_valid_slug("retake-"));
        assert!(!is_valid_slug("re--take"));
        assert!(!is_valid_slug("re_take"));
        assert!(!is_valid_slug("retake space"));
    }

    #[test]
    fn image_url_validation_rejects_protocol_relative_backslash_and_dangerous_schemes() {
        assert!(is_safe_image_url("/images/hub/agent_retake.jpg"));
        assert!(is_safe_image_url("https://cdn.7mc.vn/modes/retake.jpg"));
        assert!(is_safe_image_url("http://localhost:3000/a.png"));
        assert!(!is_safe_image_url("//evil.example.com/a.png"));
        assert!(!is_safe_image_url("/\\evil.example.com/a.png"));
        assert!(!is_safe_image_url("/images\\a.png"));
        assert!(!is_safe_image_url("javascript:alert(1)"));
        assert!(!is_safe_image_url("data:image/svg+xml,<svg/>"));
        assert!(!is_safe_image_url("/images/a\nb.jpg"));
    }

    #[test]
    fn escape_like_pattern_escapes_wildcards_and_backslashes() {
        assert_eq!(escape_like_pattern("50%_test\\a"), "50\\%\\_test\\\\a");
        assert_eq!(escape_like_pattern("retake"), "retake");
    }

    #[test]
    fn query_deserializes_boolean_and_numeric_flags() {
        let q_true: QueryServerGroup = sonic_rs::from_str(r#"{"isActive":true}"#).unwrap();
        assert_eq!(q_true.is_active, Some(true));
        let q_str_one: QueryServerGroup = sonic_rs::from_str(r#"{"isActive":"1"}"#).unwrap();
        assert_eq!(q_str_one.is_active, Some(true));
        let q_str_false: QueryServerGroup = sonic_rs::from_str(r#"{"isActive":"false"}"#).unwrap();
        assert_eq!(q_str_false.is_active, Some(false));
        let q_zero: QueryServerGroup = sonic_rs::from_str(r#"{"isActive":"0"}"#).unwrap();
        assert_eq!(q_zero.is_active, Some(false));
        let q_omitted: QueryServerGroup = sonic_rs::from_str(r"{}").unwrap();
        assert_eq!(q_omitted.is_active, None);
    }

    #[test]
    fn update_request_distinguishes_omitted_vs_explicit_null() {
        let omitted: UpdateServerGroupRequest = sonic_rs::from_str(r#"{"name":"Retake"}"#).unwrap();
        assert!(omitted.image_url.is_none());
        assert!(omitted.icon_url.is_none());

        let cleared: UpdateServerGroupRequest =
            sonic_rs::from_str(r#"{"imageUrl":null,"iconUrl":null}"#).unwrap();
        assert_eq!(cleared.image_url, Some(None));
        assert_eq!(cleared.icon_url, Some(None));
        assert_eq!(
            apply_patch_string(cleared.image_url, Some(String::from("/old.jpg"))),
            None
        );
        assert_eq!(
            apply_patch_string(cleared.icon_url, Some(String::from("/old-icon.svg"))),
            None
        );

        let updated: UpdateServerGroupRequest =
            sonic_rs::from_str(r#"{"imageUrl":"/new.jpg","iconUrl":"/new-icon.svg"}"#).unwrap();
        assert_eq!(updated.image_url, Some(Some(String::from("/new.jpg"))));
        assert_eq!(updated.icon_url, Some(Some(String::from("/new-icon.svg"))));
        assert_eq!(
            apply_patch_string(updated.image_url, Some(String::from("/old.jpg"))),
            Some(String::from("/new.jpg"))
        );
        assert_eq!(
            apply_patch_string(updated.icon_url, Some(String::from("/old-icon.svg"))),
            Some(String::from("/new-icon.svg"))
        );
    }
}
