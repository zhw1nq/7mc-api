use chrono::{DateTime, Utc};
use sqlx::FromRow;
use sqlx::types::Json;

#[derive(Debug, Clone, FromRow)]
pub struct AdminGroupRow {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub permissions: Json<Vec<String>>,
    pub server_scopes: Json<Vec<String>>,
    pub immunity: u32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct AdminRow {
    pub id: String,
    pub portal_user_id: Option<String>,
    pub steam_id64: String,
    pub name: String,
    pub permissions: Json<Vec<String>>,
    pub server_scopes: Json<Vec<String>>,
    pub immunity: u32,
    pub group_id: Option<String>,
    pub expires_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub revoked_reason: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct PortalUserRow {
    pub id: String,
    pub status: Option<String>,
    pub banned: Option<bool>,
}

#[derive(Debug, Clone, FromRow)]
pub struct PortalSteamRow {
    pub user_id: String,
    pub steam_id_64: String,
}
