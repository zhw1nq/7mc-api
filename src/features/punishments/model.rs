use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use sqlx::types::Json;
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PunishmentType {
    Ban,
    Mute,
    Gag,
    Silence,
    Kick,
    Warn,
}

impl PunishmentType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ban => "BAN",
            Self::Mute => "MUTE",
            Self::Gag => "GAG",
            Self::Silence => "SILENCE",
            Self::Kick => "KICK",
            Self::Warn => "WARN",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PunishmentStatus {
    Active,
    Expired,
    Revoked,
}

impl PunishmentStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "ACTIVE",
            Self::Expired => "EXPIRED",
            Self::Revoked => "REVOKED",
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct PunishmentRow {
    pub id: String,
    pub steam_id64: String,
    pub player_name: String,
    pub player_ip: Option<String>,
    pub target_type: u8,
    #[sqlx(rename = "type")]
    pub punishment_type: String,
    pub server_scopes: Json<Vec<String>>,
    pub created_server: Option<String>,
    pub reason: String,
    pub duration: u32,
    pub expires_at: Option<DateTime<Utc>>,
    pub admin_steam_id64: Option<String>,
    pub admin_name: String,
    pub admin_portal_user_id: Option<String>,
    pub status: String,
    pub revoked_at: Option<DateTime<Utc>>,
    pub revoked_reason: Option<String>,
    pub revoked_by_steam_id64: Option<String>,
    pub revoked_by_name: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
