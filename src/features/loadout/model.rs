use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum LoadoutTeam {
    T,
    Ct,
}

impl LoadoutTeam {
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        match self {
            Self::T => 2,
            Self::Ct => 3,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::T => "t",
            Self::Ct => "ct",
        }
    }

    #[must_use]
    pub const fn from_db(raw: u8) -> Option<Self> {
        match raw {
            2 => Some(Self::T),
            3 => Some(Self::Ct),
            _ => None,
        }
    }

    #[must_use]
    pub fn from_str_side(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "t" | "2" => Some(Self::T),
            "ct" | "3" => Some(Self::Ct),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LoadoutCategory {
    Weapons,
    Knives,
    Gloves,
    Agents,
    MusicKit,
    Pin,
    Graffiti,
}

impl LoadoutCategory {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Weapons => "weapons",
            Self::Knives => "knives",
            Self::Gloves => "gloves",
            Self::Agents => "agents",
            Self::MusicKit => "music_kit",
            Self::Pin => "pin",
            Self::Graffiti => "graffiti",
        }
    }
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct WeaponSkinRow {
    pub id: String,
    pub team: u8,
    pub weapon_defindex: u16,
    pub paint_id: u32,
    pub wear: f64,
    pub seed: u16,
    pub nametag: Option<String>,
    pub stattrak: bool,
    pub stattrak_count: u32,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct WeaponStickerRow {
    pub skin_id: String,
    pub slot: u8,
    pub sticker_id: u32,
    pub schema_id: u32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub wear: f32,
    pub scale: f32,
    pub rotation: f32,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct WeaponKeychainRow {
    pub skin_id: String,
    pub keychain_id: u32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub offset_z: f32,
    pub seed: u32,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct KnifeRow {
    pub team: u8,
    pub knife_defindex: u16,
    pub is_active: bool,
    pub paint_id: u32,
    pub wear: f64,
    pub seed: u16,
    pub nametag: Option<String>,
    pub stattrak: bool,
    pub stattrak_count: u32,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct GloveRow {
    pub team: u8,
    pub glove_defindex: u16,
    pub is_active: bool,
    pub paint_id: u32,
    pub wear: f64,
    pub seed: u16,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct AgentRow {
    pub team: u8,
    pub agent_defindex: u32,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct AgentPatchRow {
    pub team: u8,
    pub slot: u8,
    pub patch_id: u32,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct MusicKitRow {
    pub music_kit_id: u32,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct PinRow {
    pub pin_id: u32,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct GraffitiRow {
    pub graffiti_id: u32,
    pub tint_id: u32,
}
