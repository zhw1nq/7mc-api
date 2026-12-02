use std::fmt;
use std::net::IpAddr;

use chrono::{DateTime, Utc};
use garde::Validate;
use serde::{Deserialize, Deserializer, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::features::servers::model::{ServerEngine, ServerVisibility};

const MAX_SEARCH_LEN: usize = 100;

pub fn is_valid_server_address(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 255 {
        return false;
    }
    if trimmed
        .bytes()
        .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return false;
    }
    if trimmed.contains('/') || (trimmed.contains(':') && trimmed.parse::<IpAddr>().is_err()) {
        return false;
    }
    if trimmed.parse::<IpAddr>().is_ok() {
        return true;
    }
    if trimmed.starts_with('.') || trimmed.ends_with('.') || trimmed.contains("..") {
        return false;
    }
    trimmed.split('.').all(|label| {
        let len = label.len();
        len > 0
            && len <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

pub fn has_no_control_chars(value: &str) -> bool {
    !value.bytes().any(|b| b.is_ascii_control())
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn validate_uuid_str(value: &str, _context: &()) -> garde::Result {
    if uuid::Uuid::parse_str(value.trim()).is_err() {
        return Err(garde::Error::new("id must be a valid UUID"));
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_uuid_str(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && uuid::Uuid::parse_str(trimmed).is_err() {
            return Err(garde::Error::new("groupId must be a valid UUID"));
        }
    }
    Ok(())
}

#[allow(
    clippy::option_option,
    clippy::ref_option,
    clippy::trivially_copy_pass_by_ref
)]
fn validate_double_option_uuid_str(value: &Option<Option<String>>, _context: &()) -> garde::Result {
    if let Some(Some(raw)) = value {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && uuid::Uuid::parse_str(trimmed).is_err() {
            return Err(garde::Error::new("groupId must be a valid UUID"));
        }
    }
    Ok(())
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn validate_name_trimmed(value: &str, _context: &()) -> garde::Result {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 255 || !has_no_control_chars(trimmed) {
        return Err(garde::Error::new(
            "name must be 1 to 255 characters without control characters",
        ));
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_clean_name(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value {
        return validate_name_trimmed(raw, &());
    }
    Ok(())
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn validate_rcon_command(value: &str, _context: &()) -> garde::Result {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 500 || !has_no_control_chars(trimmed) {
        return Err(garde::Error::new(
            "command must be 1 to 500 characters without control characters",
        ));
    }
    Ok(())
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn validate_address_str(value: &str, _context: &()) -> garde::Result {
    if !is_valid_server_address(value) {
        return Err(garde::Error::new(
            "address must be a valid IPv4/IPv6 address or DNS hostname",
        ));
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_address_str(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value {
        return validate_address_str(raw, &());
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_region(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value {
        let trimmed = raw.trim();
        if trimmed.len() > 16 || !has_no_control_chars(trimmed) {
            return Err(garde::Error::new(
                "region must be at most 16 characters without control characters",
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
fn validate_double_option_region(value: &Option<Option<String>>, _context: &()) -> garde::Result {
    if let Some(Some(raw)) = value {
        let trimmed = raw.trim();
        if trimmed.len() > 16 || !has_no_control_chars(trimmed) {
            return Err(garde::Error::new(
                "region must be at most 16 characters without control characters",
            ));
        }
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_rcon_password(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value
        && (raw.len() > 500 || !has_no_control_chars(raw))
    {
        return Err(garde::Error::new(
            "rconPassword must be at most 500 characters without control characters",
        ));
    }
    Ok(())
}

#[allow(
    clippy::option_option,
    clippy::ref_option,
    clippy::trivially_copy_pass_by_ref
)]
fn validate_double_option_rcon_password(
    value: &Option<Option<String>>,
    _context: &(),
) -> garde::Result {
    if let Some(Some(raw)) = value
        && (raw.len() > 500 || !has_no_control_chars(raw))
    {
        return Err(garde::Error::new(
            "rconPassword must be at most 500 characters without control characters",
        ));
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

#[allow(clippy::trivially_copy_pass_by_ref)]
fn validate_slug_or_id_str(value: &str, _context: &()) -> garde::Result {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 100 || !has_no_control_chars(trimmed) {
        return Err(garde::Error::new(
            "slugOrId must be 1 to 100 characters without control characters",
        ));
    }
    Ok(())
}

fn deserialize_optional_bool<'de, D>(deserializer: D) -> Result<Option<bool>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum BoolOrString {
        Bool(bool),
        Int(i64),
        String(String),
    }

    let opt = Option::<BoolOrString>::deserialize(deserializer)?;
    match opt {
        None => Ok(None),
        Some(BoolOrString::Bool(b)) => Ok(Some(b)),
        Some(BoolOrString::Int(1)) => Ok(Some(true)),
        Some(BoolOrString::Int(0)) => Ok(Some(false)),
        Some(BoolOrString::Int(_)) => Err(serde::de::Error::custom(
            "isMaintenance must be true, false, 1, or 0",
        )),
        Some(BoolOrString::String(s)) => match s.trim() {
            "true" | "1" => Ok(Some(true)),
            "false" | "0" => Ok(Some(false)),
            "" => Ok(None),
            _ => Err(serde::de::Error::custom(
                "isMaintenance must be true, false, 1, or 0",
            )),
        },
    }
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
#[into_params(parameter_in = Path)]
pub struct ServerIdParam {
    #[garde(custom(validate_uuid_str))]
    pub id: String,
}

#[derive(Debug, Clone, Deserialize, Validate, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Path)]
pub struct ServerGroupSlugOrIdParam {
    #[garde(custom(validate_slug_or_id_str))]
    #[serde(rename = "slugOrId")]
    pub slug_or_id: String,
}

#[derive(Debug, Clone, Deserialize, Validate, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct QueryServer {
    #[garde(range(min = 1, max = 10_000))]
    pub page: Option<u64>,
    #[garde(range(min = 1, max = 100))]
    pub limit: Option<u64>,
    #[garde(custom(validate_optional_uuid_str))]
    pub group_id: Option<String>,
    #[garde(custom(validate_optional_region))]
    pub region: Option<String>,
    #[garde(skip)]
    pub visibility: Option<ServerVisibility>,
    #[garde(skip)]
    #[serde(default, deserialize_with = "deserialize_optional_bool")]
    pub is_maintenance: Option<bool>,
    #[garde(custom(validate_optional_search))]
    pub search: Option<String>,
}

#[derive(Clone, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateServerRequest {
    #[garde(custom(validate_name_trimmed))]
    pub name: String,
    #[garde(skip)]
    pub engine: Option<ServerEngine>,
    #[garde(custom(validate_address_str))]
    pub address: String,
    #[garde(range(min = 1, max = 65_535))]
    pub port: Option<u16>,
    #[garde(custom(validate_optional_region))]
    pub region: Option<String>,
    #[garde(custom(validate_optional_rcon_password))]
    pub rcon_password: Option<String>,
    #[garde(custom(validate_optional_uuid_str))]
    pub group_id: Option<String>,
    #[garde(skip)]
    pub visibility: Option<ServerVisibility>,
    #[garde(range(min = 0))]
    pub display_order: Option<i32>,
    #[garde(skip)]
    pub is_maintenance: Option<bool>,
}

impl fmt::Debug for CreateServerRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CreateServerRequest")
            .field("name", &self.name)
            .field("engine", &self.engine)
            .field("address", &self.address)
            .field("port", &self.port)
            .field("region", &self.region)
            .field(
                "rcon_password",
                &self.rcon_password.as_ref().map(|_| "[REDACTED]"),
            )
            .field("group_id", &self.group_id)
            .field("visibility", &self.visibility)
            .field("display_order", &self.display_order)
            .field("is_maintenance", &self.is_maintenance)
            .finish()
    }
}

#[derive(Clone, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateServerRequest {
    #[garde(custom(validate_optional_clean_name))]
    pub name: Option<String>,
    #[garde(skip)]
    pub engine: Option<ServerEngine>,
    #[garde(custom(validate_optional_address_str))]
    pub address: Option<String>,
    #[garde(range(min = 1, max = 65_535))]
    pub port: Option<u16>,
    #[garde(custom(validate_double_option_region))]
    #[serde(default, deserialize_with = "deserialize_double_option_string")]
    pub region: Option<Option<String>>,
    #[garde(custom(validate_double_option_rcon_password))]
    #[serde(default, deserialize_with = "deserialize_double_option_string")]
    pub rcon_password: Option<Option<String>>,
    #[garde(custom(validate_double_option_uuid_str))]
    #[serde(default, deserialize_with = "deserialize_double_option_string")]
    pub group_id: Option<Option<String>>,
    #[garde(skip)]
    pub visibility: Option<ServerVisibility>,
    #[garde(range(min = 0))]
    pub display_order: Option<i32>,
    #[garde(skip)]
    pub is_maintenance: Option<bool>,
}

impl fmt::Debug for UpdateServerRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UpdateServerRequest")
            .field("name", &self.name)
            .field("engine", &self.engine)
            .field("address", &self.address)
            .field("port", &self.port)
            .field("region", &self.region)
            .field(
                "rcon_password",
                &self
                    .rcon_password
                    .as_ref()
                    .map(|inner| inner.as_ref().map(|_| "[REDACTED]")),
            )
            .field("group_id", &self.group_id)
            .field("visibility", &self.visibility)
            .field("display_order", &self.display_order)
            .field("is_maintenance", &self.is_maintenance)
            .finish()
    }
}

#[derive(Debug, Clone, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExecuteRconRequest {
    #[garde(custom(validate_rcon_command))]
    pub command: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerResponse {
    pub id: String,
    pub name: String,
    pub engine: String,
    pub address: String,
    pub port: u16,
    pub region: Option<String>,
    pub mode_slug: Option<String>,
    pub group_id: Option<String>,
    pub visibility: String,
    pub display_order: i32,
    pub is_maintenance: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RconExecutionResponse {
    pub command: String,
    pub output: String,
}
