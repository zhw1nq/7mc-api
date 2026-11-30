use garde::Validate;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Deserialize, Validate, IntoParams)]
pub struct FaceitLookupParam {
    #[garde(length(min = 1, max = 128))]
    pub identifier: String,
}

#[derive(Debug, Default, Deserialize, Validate, IntoParams)]
pub struct FaceitAvatarQuery {
    #[serde(rename = "type")]
    #[garde(custom(validate_asset_type))]
    pub asset_type: Option<String>,
    #[garde(custom(validate_avatar_format))]
    pub format: Option<String>,
    #[garde(skip)]
    pub json: Option<String>,
}

#[derive(Debug, Default, Deserialize, Validate, IntoParams)]
pub struct FaceitHistoryQuery {
    #[garde(range(min = 1, max = 50))]
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceitBatchLookupRequest {
    #[garde(length(min = 1, max = 32), inner(length(min = 1, max = 64)))]
    pub steam_ids: Vec<String>,
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_asset_type(value: &Option<String>, _ctx: &()) -> garde::Result {
    let Some(raw) = value else {
        return Ok(());
    };
    let lower = raw.trim().to_ascii_lowercase();
    if matches!(lower.as_str(), "avatar" | "cover") {
        Ok(())
    } else {
        Err(garde::Error::new("Invalid asset type"))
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
pub struct BasicFaceitData {
    pub name: String,
    pub level: Option<u32>,
    pub avatar: Option<String>,
    pub link: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceitInfractions {
    pub last_infraction_date: Option<String>,
    pub afk: u32,
    pub leaver: u32,
    pub qm_not_checked_in: u32,
    pub qm_not_voted: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceitProfileData {
    pub player_id: String,
    pub nickname: String,
    pub avatar: Option<String>,
    pub proxy_avatar_url: Option<String>,
    pub country: Option<String>,
    pub cover_image: Option<String>,
    pub cover_featured_image: Option<String>,
    pub proxy_cover_url: Option<String>,
    pub profile_url: String,
    pub faceit_url: Option<String>,
    pub membership_type: Option<String>,
    pub memberships: Vec<String>,
    pub verified: bool,
    pub activated_at: Option<String>,
    pub steam_id64: Option<String>,
    pub steam_nickname: Option<String>,
    pub infractions: FaceitInfractions,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceitRankingData {
    pub region_position: Option<u64>,
    pub country_position: Option<u64>,
    pub global_position: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceitGameData {
    pub game_player_id: Option<String>,
    pub game_player_name: Option<String>,
    pub region: Option<String>,
    pub skill_level: Option<u32>,
    pub skill_level_label: Option<String>,
    pub faceit_elo: Option<u32>,
    pub game_profile_id: Option<String>,
    pub challenger: bool,
    pub ranking: Option<FaceitRankingData>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceitRecentMatch {
    pub match_id: String,
    pub result: String,
    pub map: Option<String>,
    pub score: Option<String>,
    pub kills: Option<String>,
    pub deaths: Option<String>,
    pub assists: Option<String>,
    pub kd_ratio: Option<String>,
    pub headshots_percent: Option<String>,
    pub adr: Option<String>,
    pub match_url: String,
    pub started_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceitStatsData {
    pub win_rate: Option<String>,
    pub wins: Option<String>,
    pub matches: Option<String>,
    pub kd_ratio: Option<String>,
    pub headshot_percentage: Option<String>,
    pub average_kills: Option<String>,
    pub average_deaths: Option<String>,
    pub average_assists: Option<String>,
    pub average_kd_ratio: Option<String>,
    pub average_headshots: Option<String>,
    pub longest_win_streak: Option<String>,
    pub current_win_streak: Option<String>,
    pub adr: Option<String>,
    pub udr: Option<String>,
    pub clutch: Option<String>,
    pub kr_ratio: Option<String>,
    pub last_match_at: Option<String>,
    pub recent_results: Vec<String>,
    pub recent_matches: Vec<FaceitRecentMatch>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceitBanItem {
    pub reason: Option<String>,
    pub starts_at: Option<String>,
    pub ends_at: Option<String>,
    #[serde(rename = "type")]
    pub ban_type: Option<String>,
    pub expired: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceitBansData {
    pub is_banned: bool,
    pub active_ban: Option<FaceitBanItem>,
    pub all_bans: Vec<FaceitBanItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceitLookupResult {
    pub profile: FaceitProfileData,
    pub game: Option<FaceitGameData>,
    pub stats: Option<FaceitStatsData>,
    pub bans: FaceitBansData,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceitInternalLookupResult {
    pub lookup: FaceitLookupResult,
    pub raw: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceitCs2Stats {
    pub matches: Option<u64>,
    pub wins: Option<u64>,
    pub win_rate: Option<f64>,
    pub current_win_streak: Option<u64>,
    pub longest_win_streak: Option<u64>,
    pub kd_ratio: Option<f64>,
    pub headshot_percentage: Option<f64>,
    pub recent_results: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceitBansSummary {
    pub has_active_ban: bool,
    pub total_bans: usize,
    pub active_ban_reason: Option<String>,
    pub bans: Vec<FaceitBanItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceitMatchHistoryItem {
    pub match_id: String,
    pub game_id: Option<String>,
    pub region: Option<String>,
    pub match_type: Option<String>,
    pub game_mode: Option<String>,
    pub max_players: Option<u32>,
    pub teams_size: Option<u32>,
    pub status: Option<String>,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub results: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceitAvatarData {
    pub avatar: Option<String>,
    pub cover_image: Option<String>,
    pub proxy_avatar_url: Option<String>,
    pub proxy_cover_url: Option<String>,
    pub proxy_json_url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceitAvatarResponse {
    pub avatar: FaceitAvatarData,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceitGameServerPlayerSummary {
    pub steam_id: String,
    pub faceit_id: Option<String>,
    pub nickname: Option<String>,
    pub level: Option<u32>,
    pub elo: Option<u32>,
    pub avatar: Option<String>,
    pub kd: Option<f64>,
    pub win_rate: Option<f64>,
    pub matches: Option<u64>,
    pub banned: bool,
    pub challenger: bool,
    pub adr: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceitPurgeCacheData {
    pub deleted_count: u64,
}
