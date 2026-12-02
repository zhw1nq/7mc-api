use serde::Deserialize;
use serde::Serialize;
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct SteamIdParam {
    #[serde(rename = "steamId64")]
    pub steam_id64: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct AvatarTargetParam {
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AvatarTarget {
    FallbackSlot(u32),
    SteamId64(String),
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerPlayerResponse {
    pub has_registered: bool,
    pub display_username: Option<String>,
    pub temporary_name: String,
    pub avatar: Option<String>,
}

pub fn validate_steam_id64(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if is_valid_steam_id64(trimmed) {
        Ok(trimmed.to_owned())
    } else {
        Err(String::from("steamId64 must be 17 to 20 digits"))
    }
}

pub fn parse_avatar_target(raw: &str) -> Result<AvatarTarget, String> {
    let trimmed = raw.trim();
    let base = if trimmed.len() > 4 && trimmed[trimmed.len() - 4..].eq_ignore_ascii_case(".png") {
        &trimmed[..trimmed.len() - 4]
    } else {
        trimmed
    };

    if base.is_empty() || !base.bytes().all(|b| b.is_ascii_digit()) {
        return Err(String::from(
            "Avatar target must be fallback slot 1-64(.png) or a 17-20 digit steamId64(.png)",
        ));
    }

    if is_valid_steam_id64(base) {
        return Ok(AvatarTarget::SteamId64(base.to_owned()));
    }

    if let Ok(slot) = base.parse::<u32>()
        && (1..=64).contains(&slot)
    {
        return Ok(AvatarTarget::FallbackSlot(slot));
    }

    Err(String::from(
        "Fallback slot must be between 1 and 64, or provide a valid 17-20 digit steamId64",
    ))
}

fn is_valid_steam_id64(val: &str) -> bool {
    (17..=20).contains(&val.len()) && val.bytes().all(|b| b.is_ascii_digit())
}

pub fn format_temporary_name(steam_id64: &str) -> String {
    let len = steam_id64.len();
    let tail = if len > 10 {
        &steam_id64[len - 10..]
    } else {
        steam_id64
    };
    format!("[7MC] - {tail}")
}
