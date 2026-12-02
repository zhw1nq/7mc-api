use std::fmt;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ServerEngine {
    Source,
    Source2,
}

impl ServerEngine {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Source2 => "source2",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ServerVisibility {
    Public,
    Hidden,
    Unlisted,
}

impl ServerVisibility {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Hidden => "hidden",
            Self::Unlisted => "unlisted",
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct ServerRow {
    pub id: String,
    pub name: String,
    pub engine: String,
    pub address: String,
    pub port: u16,
    pub region: Option<String>,
    pub group_id: Option<String>,
    pub visibility: String,
    pub display_order: i32,
    pub is_maintenance: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, FromRow)]
pub struct ServerRconTargetRow {
    pub address: String,
    pub port: u16,
    pub rcon_password: Option<String>,
}

impl fmt::Debug for ServerRconTargetRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerRconTargetRow")
            .field("address", &self.address)
            .field("port", &self.port)
            .field(
                "rcon_password",
                &self.rcon_password.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}
