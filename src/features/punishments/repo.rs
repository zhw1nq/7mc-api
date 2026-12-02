use chrono::{DateTime, Utc};
use sqlx::MySqlPool;
use sqlx::types::Json;

use crate::features::punishments::model::{PunishmentRow, PunishmentStatus, PunishmentType};

pub struct NewPunishmentRecord {
    pub id: String,
    pub steam_id64: String,
    pub player_name: String,
    pub player_ip: Option<String>,
    pub target_type: u8,
    pub punishment_type: String,
    pub server_scopes: Vec<String>,
    pub created_server: Option<String>,
    pub reason: String,
    pub duration: u32,
    pub expires_at: Option<DateTime<Utc>>,
    pub admin_steam_id64: Option<String>,
    pub admin_name: String,
}

pub async fn find_active_by_steam_id(
    pool: &MySqlPool,
    steam_id64: &str,
    now: DateTime<Utc>,
) -> Result<Vec<PunishmentRow>, sqlx::Error> {
    sqlx::query_as::<_, PunishmentRow>(
        "SELECT id, steam_id64, player_name, player_ip, target_type, type, server_scopes, created_server, reason, duration, expires_at, admin_steam_id64, admin_name, admin_portal_user_id, status, revoked_at, revoked_reason, revoked_by_steam_id64, revoked_by_name, created_at, updated_at FROM igame_punishments WHERE status = ? AND (expires_at IS NULL OR expires_at > ?) AND steam_id64 = ?",
    )
    .bind(PunishmentStatus::Active.as_str())
    .bind(now)
    .bind(steam_id64)
    .fetch_all(pool)
    .await
}

pub async fn find_active_ip_bans(
    pool: &MySqlPool,
    ip: &str,
    now: DateTime<Utc>,
) -> Result<Vec<PunishmentRow>, sqlx::Error> {
    sqlx::query_as::<_, PunishmentRow>(
        "SELECT id, steam_id64, player_name, player_ip, target_type, type, server_scopes, created_server, reason, duration, expires_at, admin_steam_id64, admin_name, admin_portal_user_id, status, revoked_at, revoked_reason, revoked_by_steam_id64, revoked_by_name, created_at, updated_at FROM igame_punishments WHERE status = ? AND (expires_at IS NULL OR expires_at > ?) AND target_type = ? AND player_ip = ? AND type = ?",
    )
    .bind(PunishmentStatus::Active.as_str())
    .bind(now)
    .bind(2_u8)
    .bind(ip)
    .bind(PunishmentType::Ban.as_str())
    .fetch_all(pool)
    .await
}

pub async fn find_all_active(
    pool: &MySqlPool,
    now: DateTime<Utc>,
) -> Result<Vec<PunishmentRow>, sqlx::Error> {
    sqlx::query_as::<_, PunishmentRow>(
        "SELECT id, steam_id64, player_name, player_ip, target_type, type, server_scopes, created_server, reason, duration, expires_at, admin_steam_id64, admin_name, admin_portal_user_id, status, revoked_at, revoked_reason, revoked_by_steam_id64, revoked_by_name, created_at, updated_at FROM igame_punishments WHERE status = ? AND (expires_at IS NULL OR expires_at > ?)",
    )
    .bind(PunishmentStatus::Active.as_str())
    .bind(now)
    .fetch_all(pool)
    .await
}

pub async fn insert_punishment(
    pool: &MySqlPool,
    record: &NewPunishmentRecord,
) -> Result<PunishmentRow, sqlx::Error> {
    sqlx::query(
        "INSERT INTO igame_punishments (id, steam_id64, player_name, player_ip, target_type, type, server_scopes, created_server, reason, duration, expires_at, admin_steam_id64, admin_name, admin_portal_user_id, status) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, ?)",
    )
    .bind(&record.id)
    .bind(&record.steam_id64)
    .bind(&record.player_name)
    .bind(&record.player_ip)
    .bind(record.target_type)
    .bind(&record.punishment_type)
    .bind(Json(&record.server_scopes))
    .bind(&record.created_server)
    .bind(&record.reason)
    .bind(record.duration)
    .bind(record.expires_at)
    .bind(&record.admin_steam_id64)
    .bind(&record.admin_name)
    .bind(PunishmentStatus::Active.as_str())
    .execute(pool)
    .await?;

    sqlx::query_as::<_, PunishmentRow>(
        "SELECT id, steam_id64, player_name, player_ip, target_type, type, server_scopes, created_server, reason, duration, expires_at, admin_steam_id64, admin_name, admin_portal_user_id, status, revoked_at, revoked_reason, revoked_by_steam_id64, revoked_by_name, created_at, updated_at FROM igame_punishments WHERE id = ? LIMIT 1",
    )
    .bind(&record.id)
    .fetch_one(pool)
    .await
}

pub async fn revoke_by_id(
    pool: &MySqlPool,
    id: &str,
    revoked_at: DateTime<Utc>,
    revoked_reason: Option<&str>,
    revoked_by_steam_id64: Option<&str>,
    revoked_by_name: Option<&str>,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE igame_punishments SET status = ?, revoked_at = ?, revoked_reason = ?, revoked_by_steam_id64 = ?, revoked_by_name = ? WHERE id = ? AND status = ?",
    )
    .bind(PunishmentStatus::Revoked.as_str())
    .bind(revoked_at)
    .bind(revoked_reason)
    .bind(revoked_by_steam_id64)
    .bind(revoked_by_name)
    .bind(id)
    .bind(PunishmentStatus::Active.as_str())
    .execute(pool)
    .await?;

    Ok(result.rows_affected())
}

pub async fn revoke_by_steam_and_type(
    pool: &MySqlPool,
    steam_id64: &str,
    punishment_type: &str,
    revoked_at: DateTime<Utc>,
    revoked_reason: Option<&str>,
    revoked_by_steam_id64: Option<&str>,
    revoked_by_name: Option<&str>,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE igame_punishments SET status = ?, revoked_at = ?, revoked_reason = ?, revoked_by_steam_id64 = ?, revoked_by_name = ? WHERE steam_id64 = ? AND type = ? AND status = ?",
    )
    .bind(PunishmentStatus::Revoked.as_str())
    .bind(revoked_at)
    .bind(revoked_reason)
    .bind(revoked_by_steam_id64)
    .bind(revoked_by_name)
    .bind(steam_id64)
    .bind(punishment_type)
    .bind(PunishmentStatus::Active.as_str())
    .execute(pool)
    .await?;

    Ok(result.rows_affected())
}
