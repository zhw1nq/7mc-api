use garde::Validate;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Deserialize, Validate, IntoParams)]
pub struct SteamLookupParam {
    #[garde(length(min = 1, max = 128))]
    pub identifier: String,
}

#[derive(Debug, Default, Deserialize, Validate, IntoParams)]
pub struct SteamAvatarQuery {
    #[garde(custom(validate_avatar_size))]
    pub size: Option<String>,
    #[garde(custom(validate_avatar_format))]
    pub format: Option<String>,
    #[garde(skip)]
    pub json: Option<String>,
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_avatar_size(value: &Option<String>, _ctx: &()) -> garde::Result {
    let Some(raw) = value else {
        return Ok(());
    };
    let lower = raw.trim().to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "small" | "medium" | "full" | "large" | "json"
    ) {
        Ok(())
    } else {
        Err(garde::Error::new("Invalid size variant"))
    }
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_avatar_format(value: &Option<String>, _ctx: &()) -> garde::Result {
    let Some(raw) = value else {
        return Ok(());
    };
    let lower = raw.trim().to_ascii_lowercase();
    if matches!(lower.as_str(), "json" | "image") {
        Ok(())
    } else {
        Err(garde::Error::new("Invalid format option"))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SteamCurrentGameData {
    pub app_id: u64,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SteamDetailsData {
    pub real_name: Option<String>,
    pub country_code: Option<String>,
    pub state_code: Option<String>,
    pub city_id: Option<u64>,
    pub created_at: Option<i64>,
    pub created_at_iso: Option<String>,
    pub persona_state: u32,
    pub persona_state_name: String,
    pub current_game: Option<SteamCurrentGameData>,
    pub primary_group_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SteamProfileData {
    #[serde(rename = "steamId64")]
    pub steam_id64: String,
    pub display_name: String,
    pub level: Option<u64>,
    pub xp: Option<u64>,
    pub xp_needed_to_level_up: Option<u64>,
    pub visibility_state: u32,
    pub visibility: String,
    pub profile_url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SteamAvatarData {
    pub url: String,
    pub medium_url: String,
    pub small_url: String,
    pub proxy_url: String,
    pub proxy_medium_url: String,
    pub proxy_small_url: String,
    pub proxy_json_url: String,
    pub hash: String,
    pub is_default: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SteamIdentitiesData {
    pub steam_id64: String,
    pub account_id: u64,
    pub friend_code: String,
    pub cs2_friend_code: String,
    pub steam_id2: String,
    pub steam_id3: String,
    pub vanity_url: Option<String>,
    pub profile_url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SteamBansData {
    pub has_bans: bool,
    pub community_banned: bool,
    pub vac_banned: bool,
    pub number_of_vac_bans: u32,
    pub number_of_game_bans: u32,
    pub days_since_last_ban: u32,
    pub economy_ban: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SteamFriendsData {
    pub total: usize,
    pub is_private: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SteamGamesData {
    pub total: usize,
    pub is_private: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SteamPlaytimeData {
    pub total_forever_minutes: u64,
    pub total_forever_hours: f64,
    pub total_2_weeks_minutes: u64,
    pub total_2_weeks_hours: f64,
    pub cs2_total_minutes: u64,
    pub cs2_total_hours: f64,
    pub cs2_recent_minutes: u64,
    pub cs2_recent_hours: f64,
    pub is_private: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SteamLookupData {
    pub profile: SteamProfileData,
    pub avatar: SteamAvatarData,
    pub identities: SteamIdentitiesData,
    pub details: SteamDetailsData,
    pub bans: Option<SteamBansData>,
    pub friends: Option<SteamFriendsData>,
    pub games: Option<SteamGamesData>,
    pub playtime: Option<SteamPlaytimeData>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BasicSteamData {
    pub steam_id64: String,
    pub display_name: String,
    pub avatar_url: String,
    pub vanity_url: Option<String>,
    pub profile_url: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SteamAvatarResponse {
    pub avatar: SteamAvatarData,
}
