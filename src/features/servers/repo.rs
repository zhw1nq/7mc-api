use sqlx::{MySql, MySqlConnection, MySqlPool, QueryBuilder};

use crate::features::servers::model::{ServerRconTargetRow, ServerRow, ServerVisibility};

pub struct NewServerRecord {
    pub id: String,
    pub name: String,
    pub engine: String,
    pub address: String,
    pub port: u16,
    pub region: Option<String>,
    pub rcon_password: Option<String>,
    pub group_id: Option<String>,
    pub visibility: String,
    pub display_order: i32,
    pub is_maintenance: bool,
}

pub struct UpdateServerRecord {
    pub name: String,
    pub engine: String,
    pub address: String,
    pub port: u16,
    pub region: Option<String>,
    pub rcon_password: Option<String>,
    pub group_id: Option<String>,
    pub visibility: String,
    pub display_order: i32,
    pub is_maintenance: bool,
}

pub struct ServerListFilter<'a> {
    pub group_id: Option<&'a str>,
    pub region: Option<&'a str>,
    pub visibility: Option<&'a str>,
    pub is_maintenance: Option<bool>,
    pub like_pattern: Option<&'a str>,
}

fn push_list_filters(qb: &mut QueryBuilder<MySql>, filter: &ServerListFilter<'_>) {
    let mut has_where = false;

    if let Some(group_id) = filter.group_id {
        qb.push(if has_where { " AND " } else { " WHERE " });
        has_where = true;
        qb.push("group_id = ");
        qb.push_bind(group_id.to_owned());
    }

    if let Some(region) = filter.region {
        qb.push(if has_where { " AND " } else { " WHERE " });
        has_where = true;
        qb.push("region = ");
        qb.push_bind(region.to_owned());
    }

    if let Some(visibility) = filter.visibility {
        qb.push(if has_where { " AND " } else { " WHERE " });
        has_where = true;
        qb.push("visibility = ");
        qb.push_bind(visibility.to_owned());
    }

    if let Some(is_maintenance) = filter.is_maintenance {
        qb.push(if has_where { " AND " } else { " WHERE " });
        has_where = true;
        qb.push("is_maintenance = ");
        qb.push_bind(is_maintenance);
    }

    if let Some(pattern) = filter.like_pattern {
        qb.push(if has_where { " AND " } else { " WHERE " });
        qb.push("(name LIKE ");
        qb.push_bind(pattern.to_owned());
        qb.push(" ESCAPE '\\\\' OR address LIKE ");
        qb.push_bind(pattern.to_owned());
        qb.push(" ESCAPE '\\\\')");
    }
}

pub async fn find_paginated(
    pool: &MySqlPool,
    filter: &ServerListFilter<'_>,
    limit: u64,
    offset: u64,
) -> Result<(Vec<ServerRow>, u64), sqlx::Error> {
    let mut count_qb = QueryBuilder::<MySql>::new("SELECT COUNT(*) FROM servers");
    push_list_filters(&mut count_qb, filter);
    let total_i64: i64 = count_qb.build_query_scalar().fetch_one(pool).await?;
    let total = total_i64.max(0).cast_unsigned();

    if total == 0 {
        return Ok((Vec::new(), 0));
    }

    let mut data_qb = QueryBuilder::<MySql>::new(
        "SELECT id, name, engine, address, port, region, group_id, visibility, display_order, is_maintenance, created_at, updated_at FROM servers",
    );
    push_list_filters(&mut data_qb, filter);
    data_qb.push(" ORDER BY display_order ASC, created_at DESC LIMIT ");
    data_qb.push_bind(limit);
    data_qb.push(" OFFSET ");
    data_qb.push_bind(offset);

    let rows = data_qb
        .build_query_as::<ServerRow>()
        .fetch_all(pool)
        .await?;
    Ok((rows, total))
}

pub async fn find_by_id(pool: &MySqlPool, id: &str) -> Result<Option<ServerRow>, sqlx::Error> {
    sqlx::query_as::<_, ServerRow>(
        "SELECT id, name, engine, address, port, region, group_id, visibility, display_order, is_maintenance, created_at, updated_at FROM servers WHERE id = ? LIMIT 1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn find_by_id_for_update(
    conn: &mut MySqlConnection,
    id: &str,
) -> Result<Option<(ServerRow, Option<String>)>, sqlx::Error> {
    let row = sqlx::query_as::<_, ServerRow>(
        "SELECT id, name, engine, address, port, region, group_id, visibility, display_order, is_maintenance, created_at, updated_at FROM servers WHERE id = ? LIMIT 1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;

    let Some(server) = row else {
        return Ok(None);
    };

    let rcon_password = sqlx::query_scalar::<_, Option<String>>(
        "SELECT rcon_password FROM servers WHERE id = ? LIMIT 1",
    )
    .bind(id)
    .fetch_one(&mut *conn)
    .await?;

    Ok(Some((server, rcon_password)))
}

pub async fn find_public_by_group_id(
    pool: &MySqlPool,
    group_id: &str,
) -> Result<Vec<ServerRow>, sqlx::Error> {
    sqlx::query_as::<_, ServerRow>(
        "SELECT id, name, engine, address, port, region, group_id, visibility, display_order, is_maintenance, created_at, updated_at FROM servers WHERE visibility = ? AND group_id = ? ORDER BY display_order ASC, created_at DESC",
    )
    .bind(ServerVisibility::Public.as_str())
    .bind(group_id)
    .fetch_all(pool)
    .await
}

pub async fn find_all_for_game(pool: &MySqlPool) -> Result<Vec<ServerRow>, sqlx::Error> {
    sqlx::query_as::<_, ServerRow>(
        "SELECT id, name, engine, address, port, region, group_id, visibility, display_order, is_maintenance, created_at, updated_at FROM servers ORDER BY display_order ASC, created_at DESC",
    )
    .fetch_all(pool)
    .await
}

pub async fn find_rcon_target_by_id(
    pool: &MySqlPool,
    id: &str,
) -> Result<Option<ServerRconTargetRow>, sqlx::Error> {
    sqlx::query_as::<_, ServerRconTargetRow>(
        "SELECT address, port, rcon_password FROM servers WHERE id = ? LIMIT 1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn find_id_by_address_port(
    pool: &MySqlPool,
    address: &str,
    port: u16,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar::<_, String>("SELECT id FROM servers WHERE address = ? AND port = ? LIMIT 1")
        .bind(address)
        .bind(port)
        .fetch_optional(pool)
        .await
}

pub async fn find_by_address_port(
    pool: &MySqlPool,
    address: &str,
    port: u16,
) -> Result<Option<ServerRow>, sqlx::Error> {
    sqlx::query_as::<_, ServerRow>(
        "SELECT id, name, engine, address, port, region, group_id, visibility, display_order, is_maintenance, created_at, updated_at FROM servers WHERE address = ? AND port = ? LIMIT 1",
    )
    .bind(address)
    .bind(port)
    .fetch_optional(pool)
    .await
}

pub async fn find_id_by_address_port_in_conn(
    conn: &mut MySqlConnection,
    address: &str,
    port: u16,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar::<_, String>("SELECT id FROM servers WHERE address = ? AND port = ? LIMIT 1")
        .bind(address)
        .bind(port)
        .fetch_optional(&mut *conn)
        .await
}

pub async fn insert(pool: &MySqlPool, record: &NewServerRecord) -> Result<ServerRow, sqlx::Error> {
    sqlx::query(
        "INSERT INTO servers (id, name, engine, address, port, region, rcon_password, group_id, visibility, display_order, is_maintenance) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&record.id)
    .bind(&record.name)
    .bind(&record.engine)
    .bind(&record.address)
    .bind(record.port)
    .bind(&record.region)
    .bind(&record.rcon_password)
    .bind(&record.group_id)
    .bind(&record.visibility)
    .bind(record.display_order)
    .bind(record.is_maintenance)
    .execute(pool)
    .await?;

    find_by_id(pool, &record.id)
        .await?
        .ok_or(sqlx::Error::RowNotFound)
}

pub async fn update_in_tx(
    tx: &mut sqlx::Transaction<'_, MySql>,
    id: &str,
    record: &UpdateServerRecord,
) -> Result<ServerRow, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE servers SET name = ?, engine = ?, address = ?, port = ?, region = ?, rcon_password = ?, group_id = ?, visibility = ?, display_order = ?, is_maintenance = ? WHERE id = ?",
    )
    .bind(&record.name)
    .bind(&record.engine)
    .bind(&record.address)
    .bind(record.port)
    .bind(&record.region)
    .bind(&record.rcon_password)
    .bind(&record.group_id)
    .bind(&record.visibility)
    .bind(record.display_order)
    .bind(record.is_maintenance)
    .bind(id)
    .execute(&mut **tx)
    .await?;

    if result.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound);
    }

    sqlx::query_as::<_, ServerRow>(
        "SELECT id, name, engine, address, port, region, group_id, visibility, display_order, is_maintenance, created_at, updated_at FROM servers WHERE id = ? LIMIT 1",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await
}

pub async fn toggle_maintenance(pool: &MySqlPool, id: &str) -> Result<ServerRow, sqlx::Error> {
    let result = sqlx::query("UPDATE servers SET is_maintenance = NOT is_maintenance WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;

    if result.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound);
    }

    find_by_id(pool, id).await?.ok_or(sqlx::Error::RowNotFound)
}

pub async fn delete_by_id(pool: &MySqlPool, id: &str) -> Result<u64, sqlx::Error> {
    let result = sqlx::query("DELETE FROM servers WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}
