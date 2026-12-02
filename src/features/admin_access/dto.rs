use chrono::{DateTime, Utc};
use garde::Validate;
use serde::{Deserialize, Deserializer, Serialize};
use utoipa::{IntoParams, ToSchema};

const MAX_ITEMS: usize = 200;
const MAX_ITEM_LEN: usize = 128;
const MAX_SEARCH_LEN: usize = 100;
const MAX_IMMUNITY: u32 = 2_147_483_647;

pub fn has_no_control_chars(value: &str) -> bool {
    !value.bytes().any(|b| b.is_ascii_control())
}

pub fn is_valid_slug(value: &str) -> bool {
    let len = value.len();
    if len == 0 || len > 100 {
        return false;
    }
    let bytes = value.as_bytes();
    if bytes[0] == b'-' || bytes[len - 1] == b'-' {
        return false;
    }
    let mut prev_hyphen = false;
    for &b in bytes {
        if b == b'-' {
            if prev_hyphen {
                return false;
            }
            prev_hyphen = true;
        } else if b.is_ascii_lowercase() || b.is_ascii_digit() {
            prev_hyphen = false;
        } else {
            return false;
        }
    }
    true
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

#[allow(clippy::trivially_copy_pass_by_ref)]
fn validate_admin_name_str(value: &str, _context: &()) -> garde::Result {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 255 || !has_no_control_chars(trimmed) {
        return Err(garde::Error::new(
            "name must be 1 to 255 characters without control characters",
        ));
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_admin_name_str(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value {
        return validate_admin_name_str(raw, &());
    }
    Ok(())
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn validate_group_name_str(value: &str, _context: &()) -> garde::Result {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 100 || !has_no_control_chars(trimmed) {
        return Err(garde::Error::new(
            "name must be 1 to 100 characters without control characters",
        ));
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_group_name_str(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value {
        return validate_group_name_str(raw, &());
    }
    Ok(())
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn validate_slug_strict(value: &str, _context: &()) -> garde::Result {
    let normalized = value.trim().to_ascii_lowercase();
    if !is_valid_slug(&normalized) {
        return Err(garde::Error::new(
            "slug must be lowercase alphanumeric with hyphens",
        ));
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_slug_strict(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value {
        return validate_slug_strict(raw, &());
    }
    Ok(())
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn validate_slug_or_id_param(value: &str, _context: &()) -> garde::Result {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 100 || !has_no_control_chars(trimmed) {
        return Err(garde::Error::new(
            "slug must be 1 to 100 characters without control characters",
        ));
    }
    Ok(())
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn validate_string_list(values: &[String], _context: &()) -> garde::Result {
    if values.len() > MAX_ITEMS {
        return Err(garde::Error::new("Array must contain at most 200 items"));
    }
    for item in values {
        let trimmed = item.trim();
        if trimmed.is_empty() || trimmed.len() > MAX_ITEM_LEN || !has_no_control_chars(trimmed) {
            return Err(garde::Error::new(
                "Each entry must be 1 to 128 characters without control characters",
            ));
        }
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_string_list(value: &Option<Vec<String>>, _context: &()) -> garde::Result {
    if let Some(list) = value {
        return validate_string_list(list, &());
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_group_ref(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && (trimmed.len() > 100 || !has_no_control_chars(trimmed)) {
            return Err(garde::Error::new(
                "groupId must be 1 to 100 characters without control characters",
            ));
        }
    }
    Ok(())
}

#[allow(
    clippy::option_option,
    clippy::ref_option,
    clippy::trivially_copy_pass_by_ref
)]
fn validate_double_option_group_ref(
    value: &Option<Option<String>>,
    _context: &(),
) -> garde::Result {
    if let Some(Some(raw)) = value {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && (trimmed.len() > 100 || !has_no_control_chars(trimmed)) {
            return Err(garde::Error::new(
                "groupId must be 1 to 100 characters without control characters",
            ));
        }
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_iso_datetime(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && DateTime::parse_from_rfc3339(trimmed).is_err() {
            return Err(garde::Error::new(
                "expiresAt must be a valid ISO-8601 timestamp",
            ));
        }
    }
    Ok(())
}

#[allow(
    clippy::option_option,
    clippy::ref_option,
    clippy::trivially_copy_pass_by_ref
)]
fn validate_double_option_iso_datetime(
    value: &Option<Option<String>>,
    _context: &(),
) -> garde::Result {
    if let Some(Some(raw)) = value {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && DateTime::parse_from_rfc3339(trimmed).is_err() {
            return Err(garde::Error::new(
                "expiresAt must be a valid ISO-8601 timestamp",
            ));
        }
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_search(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value {
        let trimmed = raw.trim();
        if trimmed.len() > MAX_SEARCH_LEN || !has_no_control_chars(trimmed) {
            return Err(garde::Error::new(
                "search must be at most 100 characters without control characters",
            ));
        }
    }
    Ok(())
}

#[allow(clippy::option_option)]
fn deserialize_double_option_string<'de, D>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Deserialize, Validate, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Path)]
pub struct AdminSteamIdParam {
    #[garde(custom(validate_steam_id64_str))]
    #[serde(rename = "steamId64")]
    pub steam_id64: String,
}

#[derive(Debug, Clone, Deserialize, Validate, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct AdminGroupSlugParam {
    #[garde(custom(validate_slug_or_id_param))]
    pub slug: String,
}

#[derive(Debug, Clone, Deserialize, Validate, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct QueryAdminDto {
    #[garde(custom(validate_optional_search))]
    pub search: Option<String>,
    #[garde(range(min = 1, max = 10_000))]
    pub page: Option<u64>,
    #[garde(range(min = 1, max = 100))]
    pub limit: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Validate, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct ServerCheckAdminQuery {
    #[garde(custom(validate_steam_id64_str))]
    #[serde(rename = "steamId64")]
    pub steam_id64: String,
}

#[derive(Debug, Clone, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateAdminRequest {
    #[garde(custom(validate_steam_id64_str))]
    #[serde(rename = "steamId64")]
    pub steam_id64: String,
    #[garde(custom(validate_admin_name_str))]
    pub name: String,
    #[garde(custom(validate_string_list))]
    pub permissions: Vec<String>,
    #[garde(custom(validate_string_list))]
    pub server_scopes: Vec<String>,
    #[garde(range(min = 0, max = MAX_IMMUNITY))]
    pub immunity: Option<u32>,
    #[garde(custom(validate_optional_group_ref))]
    pub group_id: Option<String>,
    #[garde(custom(validate_optional_iso_datetime))]
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAdminRequest {
    #[garde(custom(validate_optional_admin_name_str))]
    pub name: Option<String>,
    #[garde(custom(validate_optional_string_list))]
    pub permissions: Option<Vec<String>>,
    #[garde(custom(validate_optional_string_list))]
    pub server_scopes: Option<Vec<String>>,
    #[garde(range(min = 0, max = MAX_IMMUNITY))]
    pub immunity: Option<u32>,
    #[garde(custom(validate_double_option_group_ref))]
    #[serde(default, deserialize_with = "deserialize_double_option_string")]
    pub group_id: Option<Option<String>>,
    #[garde(custom(validate_double_option_iso_datetime))]
    #[serde(default, deserialize_with = "deserialize_double_option_string")]
    pub expires_at: Option<Option<String>>,
}

#[derive(Debug, Clone, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateAdminGroupRequest {
    #[garde(custom(validate_group_name_str))]
    pub name: String,
    #[garde(custom(validate_slug_strict))]
    pub slug: String,
    #[garde(custom(validate_string_list))]
    pub permissions: Vec<String>,
    #[garde(custom(validate_string_list))]
    pub server_scopes: Vec<String>,
    #[garde(range(min = 0, max = MAX_IMMUNITY))]
    pub immunity: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAdminGroupRequest {
    #[garde(custom(validate_optional_group_name_str))]
    pub name: Option<String>,
    #[garde(custom(validate_optional_slug_strict))]
    pub slug: Option<String>,
    #[garde(custom(validate_optional_string_list))]
    pub permissions: Option<Vec<String>>,
    #[garde(custom(validate_optional_string_list))]
    pub server_scopes: Option<Vec<String>>,
    #[garde(range(min = 0, max = MAX_IMMUNITY))]
    pub immunity: Option<u32>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminGroupResponse {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub permissions: Vec<String>,
    pub server_scopes: Vec<String>,
    pub immunity: u32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminResponse {
    pub id: String,
    pub portal_user_id: Option<String>,
    #[serde(rename = "steamId64")]
    pub steam_id64: String,
    pub name: String,
    pub permissions: Vec<String>,
    pub server_scopes: Vec<String>,
    pub immunity: u32,
    pub group_id: Option<String>,
    pub group: Option<AdminGroupResponse>,
    pub expires_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub revoked_reason: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveAdminAccessResponse {
    #[serde(rename = "steamId64")]
    pub steam_id64: String,
    pub source: &'static str,
    pub permissions: Vec<String>,
    pub server_scopes: Vec<String>,
    pub immunity: u32,
    pub expires_at: Option<DateTime<Utc>>,
    pub group_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerAdminItem {
    #[serde(rename = "steamId64")]
    pub steam_id64: String,
    pub name: String,
    pub immunity: u32,
    pub permissions: Vec<String>,
    pub groups: Vec<String>,
    pub servers: Vec<String>,
    pub expires_at: Option<i64>,
    pub expires_at_utc7: Option<String>,
    pub expires_at_iso: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerGroupItem {
    pub name: String,
    pub immunity: u32,
    pub permissions: Vec<String>,
    pub servers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerAdminSyncResponse {
    pub admins: Vec<ServerAdminItem>,
    pub groups: Vec<ServerGroupItem>,
}
