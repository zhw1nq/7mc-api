use std::net::IpAddr;

use garde::Validate;
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};

use crate::features::punishments::model::PunishmentType;

fn has_no_control_chars(value: &str) -> bool {
    !value.bytes().any(|b| b.is_ascii_control())
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn validate_steam_id64_str(value: &str, _context: &()) -> garde::Result {
    let trimmed = value.trim();
    let len = trimmed.len();
    if !(17..=20).contains(&len) || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return Err(garde::Error::new("steamId64 must be 17 to 20 digits"));
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_steam_id64_str(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return validate_steam_id64_str(trimmed, &());
        }
    }
    Ok(())
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn validate_ip_str(value: &str, _context: &()) -> garde::Result {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 45 || trimmed.parse::<IpAddr>().is_err() {
        return Err(garde::Error::new("Invalid IP address"));
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_ip_str(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return validate_ip_str(trimmed, &());
        }
    }
    Ok(())
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn validate_non_empty_clean_text(value: &str, _context: &()) -> garde::Result {
    let trimmed = value.trim();
    if trimmed.is_empty() || !has_no_control_chars(trimmed) {
        return Err(garde::Error::new(
            "Field must not be empty or contain control characters",
        ));
    }
    Ok(())
}

fn validate_optional_clean_text(value: Option<&String>, max_len: usize) -> garde::Result {
    if let Some(raw) = value {
        let trimmed = raw.trim();
        if trimmed.len() > max_len || !has_no_control_chars(trimmed) {
            return Err(garde::Error::new(
                "Field exceeds max length or contains control characters",
            ));
        }
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_text_255(value: &Option<String>, _context: &()) -> garde::Result {
    validate_optional_clean_text(value.as_ref(), 255)
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_text_100(value: &Option<String>, _context: &()) -> garde::Result {
    validate_optional_clean_text(value.as_ref(), 100)
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_server_scopes(value: &Option<Vec<String>>, _context: &()) -> garde::Result {
    if let Some(scopes) = value {
        if scopes.len() > 50 {
            return Err(garde::Error::new(
                "serverScopes must contain at most 50 entries",
            ));
        }
        for scope in scopes {
            let trimmed = scope.trim();
            if trimmed.is_empty() || trimmed.len() > 100 || !has_no_control_chars(trimmed) {
                return Err(garde::Error::new(
                    "Each serverScope must be 1 to 100 characters without control characters",
                ));
            }
        }
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_uuid_str(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && uuid::Uuid::parse_str(trimmed).is_err() {
            return Err(garde::Error::new("id must be a valid UUID"));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Deserialize, Validate, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct CheckPunishmentQuery {
    #[garde(custom(validate_steam_id64_str))]
    #[serde(rename = "steamId64")]
    pub steam_id64: String,
}

#[derive(Debug, Clone, Deserialize, Validate, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct CheckIpQuery {
    #[garde(custom(validate_ip_str))]
    pub ip: String,
}

#[derive(Debug, Clone, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreatePunishmentRequest {
    #[garde(custom(validate_steam_id64_str))]
    #[serde(rename = "steamId64")]
    pub steam_id64: String,
    #[garde(custom(validate_non_empty_clean_text), length(max = 255))]
    pub player_name: String,
    #[garde(custom(validate_optional_ip_str))]
    pub player_ip: Option<String>,
    #[garde(skip)]
    #[serde(rename = "type")]
    pub punishment_type: PunishmentType,
    #[garde(range(min = 1, max = 2))]
    pub target_type: Option<u8>,
    #[garde(custom(validate_non_empty_clean_text), length(max = 255))]
    pub reason: String,
    #[garde(skip)]
    pub duration: Option<u32>,
    #[garde(custom(validate_optional_steam_id64_str))]
    #[serde(rename = "adminSteamId64")]
    pub admin_steam_id64: Option<String>,
    #[garde(custom(validate_optional_text_255))]
    pub admin_name: Option<String>,
    #[garde(custom(validate_optional_text_100))]
    pub created_server: Option<String>,
    #[garde(custom(validate_server_scopes))]
    pub server_scopes: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RevokePunishmentRequest {
    #[garde(custom(validate_optional_uuid_str))]
    pub id: Option<String>,
    #[garde(custom(validate_optional_steam_id64_str))]
    #[serde(rename = "steamId64")]
    pub steam_id64: Option<String>,
    #[garde(skip)]
    #[serde(rename = "type")]
    pub punishment_type: Option<PunishmentType>,
    #[garde(custom(validate_optional_text_255))]
    pub revoked_reason: Option<String>,
    #[garde(custom(validate_optional_steam_id64_str))]
    #[serde(rename = "revokedBySteamId64")]
    pub revoked_by_steam_id64: Option<String>,
    #[garde(custom(validate_optional_text_255))]
    pub revoked_by_name: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ActivePunishmentInfo {
    pub id: String,
    pub reason: String,
    pub expires_at: Option<i64>,
    pub expires_at_utc7: Option<String>,
    pub admin: String,
}

#[derive(Debug, Clone, serde::Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ActiveIpBanInfo {
    pub id: String,
    pub reason: String,
    pub expires_at: Option<i64>,
    pub expires_at_utc7: Option<String>,
    pub admin: String,
    #[serde(rename = "linkedSteamId64")]
    pub linked_steam_id64: String,
    pub linked_player_name: String,
}

#[derive(Debug, Clone, serde::Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PunishmentCheckResult {
    #[serde(rename = "steamId64")]
    pub steam_id64: String,
    pub ban: Option<ActivePunishmentInfo>,
    pub mute: Option<ActivePunishmentInfo>,
    pub gag: Option<ActivePunishmentInfo>,
}

#[derive(Debug, Clone, serde::Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct IpPunishmentCheckResult {
    pub ip: String,
    pub ban: Option<ActiveIpBanInfo>,
}

#[derive(Debug, Clone, serde::Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RevokePunishmentResult {
    pub revoked: bool,
    pub revoked_count: u64,
}

#[derive(Debug, Clone, serde::Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SyncBanItem {
    pub id: String,
    #[serde(rename = "steamId64")]
    pub steam_id64: String,
    pub ip: Option<String>,
    pub expires_at: Option<i64>,
}

#[derive(Debug, Clone, serde::Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SyncPunishmentItem {
    pub id: String,
    #[serde(rename = "steamId64")]
    pub steam_id64: String,
    pub expires_at: Option<i64>,
}

#[derive(Debug, Clone, serde::Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PunishmentSyncResult {
    pub total: usize,
    pub synced_at: i64,
    pub bans: Vec<SyncBanItem>,
    pub mutes: Vec<SyncPunishmentItem>,
    pub gags: Vec<SyncPunishmentItem>,
}

#[derive(Debug, Clone, serde::Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PunishmentResponse {
    pub id: String,
    #[serde(rename = "steamId64")]
    pub steam_id64: String,
    pub player_name: String,
    pub player_ip: Option<String>,
    pub target_type: u8,
    #[serde(rename = "type")]
    pub punishment_type: String,
    pub server_scopes: Vec<String>,
    pub created_server: Option<String>,
    pub reason: String,
    pub duration: u32,
    pub expires_at: Option<chrono::DateTime<chrono::Utc>>,
    #[serde(rename = "adminSteamId64")]
    pub admin_steam_id64: Option<String>,
    pub admin_name: String,
    pub admin_portal_user_id: Option<String>,
    pub status: String,
    pub revoked_at: Option<chrono::DateTime<chrono::Utc>>,
    pub revoked_reason: Option<String>,
    #[serde(rename = "revokedBySteamId64")]
    pub revoked_by_steam_id64: Option<String>,
    pub revoked_by_name: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}
