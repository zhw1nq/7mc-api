use sqlx::{MySql, MySqlConnection, MySqlPool};

use crate::features::modes::model::ServerGroupRow;

pub struct NewServerGroupRecord {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub description: Option<String>,
    pub short_description: Option<String>,
    pub image_url: Option<String>,
    pub icon_url: Option<String>,
    pub display_order: i32,
    pub is_active: bool,
}

pub struct UpdateServerGroupRecord {
    pub name: String,
    pub slug: String,
    pub description: Option<String>,
    pub short_description: Option<String>,
    pub image_url: Option<String>,
    pub icon_url: Option<String>,
    pub display_order: i32,
    pub is_active: bool,
}

pub async fn find_all(
    pool: &MySqlPool,
    is_active: Option<bool>,
    like_pattern: Option<&str>,
) -> Result<Vec<ServerGroupRow>, sqlx::Error> {
    match (is_active, like_pattern) {
        (Some(active), Some(pattern)) => {
            sqlx::query_as::<_, ServerGroupRow>(
                "SELECT id, name, slug, description, short_description, image_url, icon_url, display_order, is_active, created_at, updated_at FROM server_groups WHERE is_active = ? AND (name LIKE ? ESCAPE '\\\\' OR slug LIKE ? ESCAPE '\\\\') ORDER BY display_order ASC, created_at ASC",
            )
            .bind(active)
            .bind(pattern)
            .bind(pattern)
            .fetch_all(pool)
            .await
        }
        (Some(active), None) => {
            sqlx::query_as::<_, ServerGroupRow>(
                "SELECT id, name, slug, description, short_description, image_url, icon_url, display_order, is_active, created_at, updated_at FROM server_groups WHERE is_active = ? ORDER BY display_order ASC, created_at ASC",
            )
            .bind(active)
            .fetch_all(pool)
            .await
        }
        (None, Some(pattern)) => {
            sqlx::query_as::<_, ServerGroupRow>(
                "SELECT id, name, slug, description, short_description, image_url, icon_url, display_order, is_active, created_at, updated_at FROM server_groups WHERE (name LIKE ? ESCAPE '\\\\' OR slug LIKE ? ESCAPE '\\\\') ORDER BY display_order ASC, created_at ASC",
            )
            .bind(pattern)
            .bind(pattern)
            .fetch_all(pool)
            .await
        }
        (None, None) => {
            sqlx::query_as::<_, ServerGroupRow>(
                "SELECT id, name, slug, description, short_description, image_url, icon_url, display_order, is_active, created_at, updated_at FROM server_groups ORDER BY display_order ASC, created_at ASC",
            )
            .fetch_all(pool)
            .await
        }
    }
}

pub async fn find_all_id_and_slug(pool: &MySqlPool) -> Result<Vec<(String, String)>, sqlx::Error> {
    sqlx::query_as::<_, (String, String)>("SELECT id, slug FROM server_groups")
        .fetch_all(pool)
        .await
}

pub async fn find_by_id(pool: &MySqlPool, id: &str) -> Result<Option<ServerGroupRow>, sqlx::Error> {
    sqlx::query_as::<_, ServerGroupRow>(
        "SELECT id, name, slug, description, short_description, image_url, icon_url, display_order, is_active, created_at, updated_at FROM server_groups WHERE id = ? LIMIT 1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn find_by_id_or_slug(
    pool: &MySqlPool,
    slug_or_id: &str,
) -> Result<Option<ServerGroupRow>, sqlx::Error> {
    sqlx::query_as::<_, ServerGroupRow>(
        "SELECT id, name, slug, description, short_description, image_url, icon_url, display_order, is_active, created_at, updated_at FROM server_groups WHERE slug = ? OR id = ? LIMIT 1",
    )
    .bind(slug_or_id)
    .bind(slug_or_id)
    .fetch_optional(pool)
    .await
}

pub async fn find_by_id_for_update(
    conn: &mut MySqlConnection,
    id: &str,
) -> Result<Option<ServerGroupRow>, sqlx::Error> {
    sqlx::query_as::<_, ServerGroupRow>(
        "SELECT id, name, slug, description, short_description, image_url, icon_url, display_order, is_active, created_at, updated_at FROM server_groups WHERE id = ? LIMIT 1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

pub async fn find_by_slug(
    pool: &MySqlPool,
    slug: &str,
) -> Result<Option<ServerGroupRow>, sqlx::Error> {
    sqlx::query_as::<_, ServerGroupRow>(
        "SELECT id, name, slug, description, short_description, image_url, icon_url, display_order, is_active, created_at, updated_at FROM server_groups WHERE slug = ? LIMIT 1",
    )
    .bind(slug)
    .fetch_optional(pool)
    .await
}

pub async fn find_by_slug_in_conn(
    conn: &mut MySqlConnection,
    slug: &str,
) -> Result<Option<ServerGroupRow>, sqlx::Error> {
    sqlx::query_as::<_, ServerGroupRow>(
        "SELECT id, name, slug, description, short_description, image_url, icon_url, display_order, is_active, created_at, updated_at FROM server_groups WHERE slug = ? LIMIT 1",
    )
    .bind(slug)
    .fetch_optional(&mut *conn)
    .await
}

pub async fn insert(
    pool: &MySqlPool,
    record: &NewServerGroupRecord,
) -> Result<ServerGroupRow, sqlx::Error> {
    sqlx::query(
        "INSERT INTO server_groups (id, name, slug, description, short_description, image_url, icon_url, display_order, is_active) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&record.id)
    .bind(&record.name)
    .bind(&record.slug)
    .bind(&record.description)
    .bind(&record.short_description)
    .bind(&record.image_url)
    .bind(&record.icon_url)
    .bind(record.display_order)
    .bind(record.is_active)
    .execute(pool)
    .await?;

    sqlx::query_as::<_, ServerGroupRow>(
        "SELECT id, name, slug, description, short_description, image_url, icon_url, display_order, is_active, created_at, updated_at FROM server_groups WHERE id = ? LIMIT 1",
    )
    .bind(&record.id)
    .fetch_one(pool)
    .await
}

pub async fn update_in_tx(
    tx: &mut sqlx::Transaction<'_, MySql>,
    id: &str,
    record: &UpdateServerGroupRecord,
) -> Result<ServerGroupRow, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE server_groups SET name = ?, slug = ?, description = ?, short_description = ?, image_url = ?, icon_url = ?, display_order = ?, is_active = ? WHERE id = ?",
    )
    .bind(&record.name)
    .bind(&record.slug)
    .bind(&record.description)
    .bind(&record.short_description)
    .bind(&record.image_url)
    .bind(&record.icon_url)
    .bind(record.display_order)
    .bind(record.is_active)
    .bind(id)
    .execute(&mut **tx)
    .await?;

    if result.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound);
    }

    sqlx::query_as::<_, ServerGroupRow>(
        "SELECT id, name, slug, description, short_description, image_url, icon_url, display_order, is_active, created_at, updated_at FROM server_groups WHERE id = ? LIMIT 1",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await
}

pub async fn delete_by_id(pool: &MySqlPool, id: &str) -> Result<u64, sqlx::Error> {
    let result = sqlx::query("DELETE FROM server_groups WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}
