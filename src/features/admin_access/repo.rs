use chrono::{DateTime, Utc};
use sqlx::types::Json;
use sqlx::{MySql, MySqlConnection, MySqlPool, QueryBuilder};

use crate::features::admin_access::model::{
    AdminGroupRow, AdminRow, PortalSteamRow, PortalUserRow,
};

pub struct NewAdminRecord {
    pub id: String,
    pub portal_user_id: String,
    pub steam_id64: String,
    pub name: String,
    pub permissions: Vec<String>,
    pub server_scopes: Vec<String>,
    pub immunity: u32,
    pub group_id: Option<String>,
    pub expires_at: Option<DateTime<Utc>>,
}

pub struct UpdateAdminRecord {
    pub name: String,
    pub permissions: Vec<String>,
    pub server_scopes: Vec<String>,
    pub immunity: u32,
    pub group_id: Option<String>,
    pub expires_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub revoked_reason: Option<String>,
}

pub struct NewAdminGroupRecord {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub permissions: Vec<String>,
    pub server_scopes: Vec<String>,
    pub immunity: u32,
}

pub struct UpdateAdminGroupRecord {
    pub name: String,
    pub slug: String,
    pub permissions: Vec<String>,
    pub server_scopes: Vec<String>,
    pub immunity: u32,
}

pub async fn find_portal_steam_by_steam_id64(
    pool: &MySqlPool,
    steam_id64: &str,
) -> Result<Option<PortalSteamRow>, sqlx::Error> {
    sqlx::query_as::<_, PortalSteamRow>(
        "SELECT user_id, steam_id_64 FROM steam_profile WHERE steam_id_64 = ? LIMIT 1",
    )
    .bind(steam_id64)
    .fetch_optional(pool)
    .await
}

pub async fn find_portal_steam_by_user_id(
    pool: &MySqlPool,
    user_id: &str,
) -> Result<Option<PortalSteamRow>, sqlx::Error> {
    sqlx::query_as::<_, PortalSteamRow>(
        "SELECT user_id, steam_id_64 FROM steam_profile WHERE user_id = ? LIMIT 1",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await
}

pub async fn find_portal_user_by_id(
    pool: &MySqlPool,
    user_id: &str,
) -> Result<Option<PortalUserRow>, sqlx::Error> {
    sqlx::query_as::<_, PortalUserRow>("SELECT id, status, banned FROM `user` WHERE id = ? LIMIT 1")
        .bind(user_id)
        .fetch_optional(pool)
        .await
}

pub async fn find_admin_by_steam_or_portal_user(
    pool: &MySqlPool,
    steam_id64: &str,
    portal_user_id: &str,
) -> Result<Option<AdminRow>, sqlx::Error> {
    sqlx::query_as::<_, AdminRow>(
        "SELECT id, portal_user_id, steam_id64, name, permissions, server_scopes, immunity, group_id, expires_at, revoked_at, revoked_reason, created_at, updated_at FROM igame_admins WHERE steam_id64 = ? OR portal_user_id = ? LIMIT 1",
    )
    .bind(steam_id64)
    .bind(portal_user_id)
    .fetch_optional(pool)
    .await
}

pub async fn find_admin_by_steam_id64(
    pool: &MySqlPool,
    steam_id64: &str,
) -> Result<Option<AdminRow>, sqlx::Error> {
    sqlx::query_as::<_, AdminRow>(
        "SELECT id, portal_user_id, steam_id64, name, permissions, server_scopes, immunity, group_id, expires_at, revoked_at, revoked_reason, created_at, updated_at FROM igame_admins WHERE steam_id64 = ? LIMIT 1",
    )
    .bind(steam_id64)
    .fetch_optional(pool)
    .await
}

pub async fn find_admin_by_steam_for_update(
    conn: &mut MySqlConnection,
    steam_id64: &str,
) -> Result<Option<AdminRow>, sqlx::Error> {
    sqlx::query_as::<_, AdminRow>(
        "SELECT id, portal_user_id, steam_id64, name, permissions, server_scopes, immunity, group_id, expires_at, revoked_at, revoked_reason, created_at, updated_at FROM igame_admins WHERE steam_id64 = ? LIMIT 1 FOR UPDATE",
    )
    .bind(steam_id64)
    .fetch_optional(&mut *conn)
    .await
}

pub async fn insert_admin(
    pool: &MySqlPool,
    record: &NewAdminRecord,
) -> Result<AdminRow, sqlx::Error> {
    sqlx::query(
        "INSERT INTO igame_admins (id, portal_user_id, steam_id64, name, permissions, server_scopes, immunity, group_id, expires_at, revoked_at, revoked_reason) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, NULL)",
    )
    .bind(&record.id)
    .bind(&record.portal_user_id)
    .bind(&record.steam_id64)
    .bind(&record.name)
    .bind(Json(&record.permissions))
    .bind(Json(&record.server_scopes))
    .bind(record.immunity)
    .bind(&record.group_id)
    .bind(record.expires_at)
    .execute(pool)
    .await?;

    sqlx::query_as::<_, AdminRow>(
        "SELECT id, portal_user_id, steam_id64, name, permissions, server_scopes, immunity, group_id, expires_at, revoked_at, revoked_reason, created_at, updated_at FROM igame_admins WHERE id = ? LIMIT 1",
    )
    .bind(&record.id)
    .fetch_one(pool)
    .await
}

pub async fn update_admin_in_tx(
    tx: &mut sqlx::Transaction<'_, MySql>,
    id: &str,
    record: &UpdateAdminRecord,
) -> Result<AdminRow, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE igame_admins SET name = ?, permissions = ?, server_scopes = ?, immunity = ?, group_id = ?, expires_at = ?, revoked_at = ?, revoked_reason = ? WHERE id = ?",
    )
    .bind(&record.name)
    .bind(Json(&record.permissions))
    .bind(Json(&record.server_scopes))
    .bind(record.immunity)
    .bind(&record.group_id)
    .bind(record.expires_at)
    .bind(record.revoked_at)
    .bind(&record.revoked_reason)
    .bind(id)
    .execute(&mut **tx)
    .await?;

    if result.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound);
    }

    sqlx::query_as::<_, AdminRow>(
        "SELECT id, portal_user_id, steam_id64, name, permissions, server_scopes, immunity, group_id, expires_at, revoked_at, revoked_reason, created_at, updated_at FROM igame_admins WHERE id = ? LIMIT 1",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await
}

pub async fn backfill_admin_portal_user_id(
    pool: &MySqlPool,
    admin_id: &str,
    portal_user_id: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE igame_admins SET portal_user_id = ? WHERE id = ? AND portal_user_id IS NULL",
    )
    .bind(portal_user_id)
    .bind(admin_id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn revoke_admin_in_tx(
    tx: &mut sqlx::Transaction<'_, MySql>,
    id: &str,
    revoked_at: DateTime<Utc>,
    revoked_reason: &str,
) -> Result<(), sqlx::Error> {
    let result =
        sqlx::query("UPDATE igame_admins SET revoked_at = ?, revoked_reason = ? WHERE id = ?")
            .bind(revoked_at)
            .bind(revoked_reason)
            .bind(id)
            .execute(&mut **tx)
            .await?;

    if result.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound);
    }
    Ok(())
}

pub async fn find_admins_paginated(
    pool: &MySqlPool,
    like_pattern: Option<&str>,
    limit: u64,
    offset: u64,
) -> Result<(Vec<AdminRow>, u64), sqlx::Error> {
    let mut count_qb = QueryBuilder::<MySql>::new("SELECT COUNT(*) FROM igame_admins");
    if let Some(pattern) = like_pattern {
        count_qb.push(" WHERE (steam_id64 LIKE ");
        count_qb.push_bind(pattern.to_owned());
        count_qb.push(" ESCAPE '\\\\' OR name LIKE ");
        count_qb.push_bind(pattern.to_owned());
        count_qb.push(" ESCAPE '\\\\')");
    }
    let total_i64: i64 = count_qb.build_query_scalar().fetch_one(pool).await?;
    let total = total_i64.max(0).cast_unsigned();

    if total == 0 {
        return Ok((Vec::new(), 0));
    }

    let mut data_qb = QueryBuilder::<MySql>::new(
        "SELECT id, portal_user_id, steam_id64, name, permissions, server_scopes, immunity, group_id, expires_at, revoked_at, revoked_reason, created_at, updated_at FROM igame_admins",
    );
    if let Some(pattern) = like_pattern {
        data_qb.push(" WHERE (steam_id64 LIKE ");
        data_qb.push_bind(pattern.to_owned());
        data_qb.push(" ESCAPE '\\\\' OR name LIKE ");
        data_qb.push_bind(pattern.to_owned());
        data_qb.push(" ESCAPE '\\\\')");
    }
    data_qb.push(" ORDER BY created_at DESC LIMIT ");
    data_qb.push_bind(limit);
    data_qb.push(" OFFSET ");
    data_qb.push_bind(offset);

    let rows = data_qb.build_query_as::<AdminRow>().fetch_all(pool).await?;
    Ok((rows, total))
}

pub async fn find_active_admins(
    pool: &MySqlPool,
    now: DateTime<Utc>,
) -> Result<Vec<AdminRow>, sqlx::Error> {
    sqlx::query_as::<_, AdminRow>(
        "SELECT id, portal_user_id, steam_id64, name, permissions, server_scopes, immunity, group_id, expires_at, revoked_at, revoked_reason, created_at, updated_at FROM igame_admins WHERE revoked_at IS NULL AND (expires_at IS NULL OR expires_at > ?) ORDER BY immunity DESC",
    )
    .bind(now)
    .fetch_all(pool)
    .await
}

pub async fn find_active_admin_by_steam_id64(
    pool: &MySqlPool,
    steam_id64: &str,
    now: DateTime<Utc>,
) -> Result<Option<AdminRow>, sqlx::Error> {
    sqlx::query_as::<_, AdminRow>(
        "SELECT id, portal_user_id, steam_id64, name, permissions, server_scopes, immunity, group_id, expires_at, revoked_at, revoked_reason, created_at, updated_at FROM igame_admins WHERE steam_id64 = ? AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at > ?) LIMIT 1",
    )
    .bind(steam_id64)
    .bind(now)
    .fetch_optional(pool)
    .await
}

pub async fn find_group_portal_user_ids(
    pool: &MySqlPool,
    group_id: &str,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar::<_, String>(
        "SELECT COALESCE(a.portal_user_id, sp.user_id) AS uid FROM igame_admins a LEFT JOIN steam_profile sp ON sp.steam_id_64 = a.steam_id64 WHERE a.group_id = ? AND COALESCE(a.portal_user_id, sp.user_id) IS NOT NULL",
    )
    .bind(group_id)
    .fetch_all(pool)
    .await
}

pub async fn find_group_portal_user_ids_in_conn(
    conn: &mut MySqlConnection,
    group_id: &str,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar::<_, String>(
        "SELECT COALESCE(a.portal_user_id, sp.user_id) AS uid FROM igame_admins a LEFT JOIN steam_profile sp ON sp.steam_id_64 = a.steam_id64 WHERE a.group_id = ? AND COALESCE(a.portal_user_id, sp.user_id) IS NOT NULL",
    )
    .bind(group_id)
    .fetch_all(&mut *conn)
    .await
}

pub async fn find_group_by_id(
    pool: &MySqlPool,
    id: &str,
) -> Result<Option<AdminGroupRow>, sqlx::Error> {
    sqlx::query_as::<_, AdminGroupRow>(
        "SELECT id, name, slug, permissions, server_scopes, immunity, created_at, updated_at FROM igame_admin_groups WHERE id = ? LIMIT 1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn find_group_by_id_or_slug(
    pool: &MySqlPool,
    id: &str,
    slug: &str,
) -> Result<Option<AdminGroupRow>, sqlx::Error> {
    sqlx::query_as::<_, AdminGroupRow>(
        "SELECT id, name, slug, permissions, server_scopes, immunity, created_at, updated_at FROM igame_admin_groups WHERE id = ? OR slug = ? LIMIT 1",
    )
    .bind(id)
    .bind(slug)
    .fetch_optional(pool)
    .await
}

pub async fn find_group_by_id_or_slug_for_update(
    conn: &mut MySqlConnection,
    id: &str,
    slug: &str,
) -> Result<Option<AdminGroupRow>, sqlx::Error> {
    sqlx::query_as::<_, AdminGroupRow>(
        "SELECT id, name, slug, permissions, server_scopes, immunity, created_at, updated_at FROM igame_admin_groups WHERE id = ? OR slug = ? LIMIT 1 FOR UPDATE",
    )
    .bind(id)
    .bind(slug)
    .fetch_optional(&mut *conn)
    .await
}

pub async fn find_group_by_slug(
    pool: &MySqlPool,
    slug: &str,
) -> Result<Option<AdminGroupRow>, sqlx::Error> {
    sqlx::query_as::<_, AdminGroupRow>(
        "SELECT id, name, slug, permissions, server_scopes, immunity, created_at, updated_at FROM igame_admin_groups WHERE slug = ? LIMIT 1",
    )
    .bind(slug)
    .fetch_optional(pool)
    .await
}

pub async fn find_group_by_slug_in_conn(
    conn: &mut MySqlConnection,
    slug: &str,
) -> Result<Option<AdminGroupRow>, sqlx::Error> {
    sqlx::query_as::<_, AdminGroupRow>(
        "SELECT id, name, slug, permissions, server_scopes, immunity, created_at, updated_at FROM igame_admin_groups WHERE slug = ? LIMIT 1",
    )
    .bind(slug)
    .fetch_optional(&mut *conn)
    .await
}

pub async fn insert_group(
    pool: &MySqlPool,
    record: &NewAdminGroupRecord,
) -> Result<AdminGroupRow, sqlx::Error> {
    sqlx::query(
        "INSERT INTO igame_admin_groups (id, name, slug, permissions, server_scopes, immunity) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&record.id)
    .bind(&record.name)
    .bind(&record.slug)
    .bind(Json(&record.permissions))
    .bind(Json(&record.server_scopes))
    .bind(record.immunity)
    .execute(pool)
    .await?;

    sqlx::query_as::<_, AdminGroupRow>(
        "SELECT id, name, slug, permissions, server_scopes, immunity, created_at, updated_at FROM igame_admin_groups WHERE id = ? LIMIT 1",
    )
    .bind(&record.id)
    .fetch_one(pool)
    .await
}

pub async fn update_group_in_tx(
    tx: &mut sqlx::Transaction<'_, MySql>,
    id: &str,
    record: &UpdateAdminGroupRecord,
) -> Result<AdminGroupRow, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE igame_admin_groups SET name = ?, slug = ?, permissions = ?, server_scopes = ?, immunity = ? WHERE id = ?",
    )
    .bind(&record.name)
    .bind(&record.slug)
    .bind(Json(&record.permissions))
    .bind(Json(&record.server_scopes))
    .bind(record.immunity)
    .bind(id)
    .execute(&mut **tx)
    .await?;

    if result.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound);
    }

    sqlx::query_as::<_, AdminGroupRow>(
        "SELECT id, name, slug, permissions, server_scopes, immunity, created_at, updated_at FROM igame_admin_groups WHERE id = ? LIMIT 1",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await
}

pub async fn delete_group_in_tx(
    tx: &mut sqlx::Transaction<'_, MySql>,
    id: &str,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query("DELETE FROM igame_admin_groups WHERE id = ?")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(result.rows_affected())
}

pub async fn find_groups_paginated(
    pool: &MySqlPool,
    like_pattern: Option<&str>,
    limit: u64,
    offset: u64,
) -> Result<(Vec<AdminGroupRow>, u64), sqlx::Error> {
    let mut count_qb = QueryBuilder::<MySql>::new("SELECT COUNT(*) FROM igame_admin_groups");
    if let Some(pattern) = like_pattern {
        count_qb.push(" WHERE (name LIKE ");
        count_qb.push_bind(pattern.to_owned());
        count_qb.push(" ESCAPE '\\\\' OR slug LIKE ");
        count_qb.push_bind(pattern.to_owned());
        count_qb.push(" ESCAPE '\\\\')");
    }
    let total_i64: i64 = count_qb.build_query_scalar().fetch_one(pool).await?;
    let total = total_i64.max(0).cast_unsigned();

    if total == 0 {
        return Ok((Vec::new(), 0));
    }

    let mut data_qb = QueryBuilder::<MySql>::new(
        "SELECT id, name, slug, permissions, server_scopes, immunity, created_at, updated_at FROM igame_admin_groups",
    );
    if let Some(pattern) = like_pattern {
        data_qb.push(" WHERE (name LIKE ");
        data_qb.push_bind(pattern.to_owned());
        data_qb.push(" ESCAPE '\\\\' OR slug LIKE ");
        data_qb.push_bind(pattern.to_owned());
        data_qb.push(" ESCAPE '\\\\')");
    }
    data_qb.push(" ORDER BY created_at DESC LIMIT ");
    data_qb.push_bind(limit);
    data_qb.push(" OFFSET ");
    data_qb.push_bind(offset);

    let rows = data_qb
        .build_query_as::<AdminGroupRow>()
        .fetch_all(pool)
        .await?;
    Ok((rows, total))
}

pub async fn find_all_groups_ordered(pool: &MySqlPool) -> Result<Vec<AdminGroupRow>, sqlx::Error> {
    sqlx::query_as::<_, AdminGroupRow>(
        "SELECT id, name, slug, permissions, server_scopes, immunity, created_at, updated_at FROM igame_admin_groups ORDER BY immunity DESC, name ASC",
    )
    .fetch_all(pool)
    .await
}
