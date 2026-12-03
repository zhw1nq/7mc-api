use chrono::{DateTime, Utc};
use garde::Validate;
use serde::{Deserialize, Deserializer, Serialize};
use utoipa::{IntoParams, ToSchema};

const MAX_DESCRIPTION_LEN: usize = 65_535;
const MAX_SEARCH_LEN: usize = 100;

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

pub fn is_safe_image_url(value: &str) -> bool {
    if value.is_empty() || value.len() > 500 || !has_no_control_chars(value) {
        return false;
    }
    if value.starts_with('/') {
        return !value.starts_with("//") && !value.contains('\\');
    }
    let Ok(parsed) = reqwest::Url::parse(value) else {
        return false;
    };
    let scheme = parsed.scheme();
    (scheme == "http" || scheme == "https") && parsed.host_str().is_some()
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn validate_uuid_str(value: &str, _context: &()) -> garde::Result {
    if uuid::Uuid::parse_str(value.trim()).is_err() {
        return Err(garde::Error::new("id must be a valid UUID"));
    }
    Ok(())
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn validate_name_trimmed(value: &str, _context: &()) -> garde::Result {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 100 || !has_no_control_chars(trimmed) {
        return Err(garde::Error::new(
            "name must be 1 to 100 characters without control characters",
        ));
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_name_trimmed(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value {
        return validate_name_trimmed(raw, &());
    }
    Ok(())
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn validate_slug_str(value: &str, _context: &()) -> garde::Result {
    if !is_valid_slug(value.trim()) {
        return Err(garde::Error::new(
            "Slug must be lowercase alphanumeric with hyphens",
        ));
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_slug_str(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value {
        return validate_slug_str(raw, &());
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_description(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value
        && (raw.len() > MAX_DESCRIPTION_LEN || raw.bytes().any(|b| b == 0))
    {
        return Err(garde::Error::new(
            "description must be at most 65535 characters without null bytes",
        ));
    }
    Ok(())
}

#[allow(
    clippy::option_option,
    clippy::ref_option,
    clippy::trivially_copy_pass_by_ref
)]
fn validate_double_option_description(
    value: &Option<Option<String>>,
    _context: &(),
) -> garde::Result {
    if let Some(Some(raw)) = value
        && (raw.len() > MAX_DESCRIPTION_LEN || raw.bytes().any(|b| b == 0))
    {
        return Err(garde::Error::new(
            "description must be at most 65535 characters without null bytes",
        ));
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_short_desc(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value {
        let trimmed = raw.trim();
        if trimmed.len() > 255 || !has_no_control_chars(trimmed) {
            return Err(garde::Error::new(
                "shortDescription must be at most 255 characters without control characters",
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
fn validate_double_option_short_desc(
    value: &Option<Option<String>>,
    _context: &(),
) -> garde::Result {
    if let Some(Some(raw)) = value {
        let trimmed = raw.trim();
        if trimmed.len() > 255 || !has_no_control_chars(trimmed) {
            return Err(garde::Error::new(
                "shortDescription must be at most 255 characters without control characters",
            ));
        }
    }
    Ok(())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_optional_image_url(value: &Option<String>, _context: &()) -> garde::Result {
    if let Some(raw) = value {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && !is_safe_image_url(trimmed) {
            return Err(garde::Error::new(
                "imageUrl must be a valid relative path or http/https URL",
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
fn validate_double_option_image_url(
    value: &Option<Option<String>>,
    _context: &(),
) -> garde::Result {
    if let Some(Some(raw)) = value {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && !is_safe_image_url(trimmed) {
            return Err(garde::Error::new(
                "imageUrl must be a valid relative path or http/https URL",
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
            "isActive must be true, false, 1, or 0",
        )),
        Some(BoolOrString::String(s)) => match s.trim() {
            "true" | "1" => Ok(Some(true)),
            "false" | "0" => Ok(Some(false)),
            "" => Ok(None),
            _ => Err(serde::de::Error::custom(
                "isActive must be true, false, 1, or 0",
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
pub struct ModeIdParam {
    #[garde(custom(validate_uuid_str))]
    pub id: String,
}

#[derive(Debug, Clone, Deserialize, Validate, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct QueryServerGroup {
    #[garde(skip)]
    #[serde(default, deserialize_with = "deserialize_optional_bool")]
    pub is_active: Option<bool>,
    #[garde(custom(validate_optional_search))]
    pub search: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateServerGroupRequest {
    #[garde(custom(validate_name_trimmed))]
    pub name: String,
    #[garde(custom(validate_slug_str))]
    pub slug: String,
    #[garde(custom(validate_optional_description))]
    pub description: Option<String>,
    #[garde(custom(validate_optional_short_desc))]
    pub short_description: Option<String>,
    #[garde(custom(validate_optional_image_url))]
    pub image_url: Option<String>,
    #[garde(custom(validate_optional_image_url))]
    pub icon_url: Option<String>,
    #[garde(range(min = 0))]
    pub display_order: Option<i32>,
    #[garde(skip)]
    pub is_active: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateServerGroupRequest {
    #[garde(custom(validate_optional_name_trimmed))]
    pub name: Option<String>,
    #[garde(custom(validate_optional_slug_str))]
    pub slug: Option<String>,
    #[garde(custom(validate_double_option_description))]
    #[serde(default, deserialize_with = "deserialize_double_option_string")]
    pub description: Option<Option<String>>,
    #[garde(custom(validate_double_option_short_desc))]
    #[serde(default, deserialize_with = "deserialize_double_option_string")]
    pub short_description: Option<Option<String>>,
    #[garde(custom(validate_double_option_image_url))]
    #[serde(default, deserialize_with = "deserialize_double_option_string")]
    pub image_url: Option<Option<String>>,
    #[garde(custom(validate_double_option_image_url))]
    #[serde(default, deserialize_with = "deserialize_double_option_string")]
    pub icon_url: Option<Option<String>>,
    #[garde(range(min = 0))]
    pub display_order: Option<i32>,
    #[garde(skip)]
    pub is_active: Option<bool>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerGroupResponse {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub description: Option<String>,
    pub short_description: Option<String>,
    pub image_url: Option<String>,
    pub icon_url: Option<String>,
    pub display_order: i32,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
