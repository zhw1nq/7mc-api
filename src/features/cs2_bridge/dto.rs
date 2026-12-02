use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

const MAX_TEXT_LEN: usize = 255;
const MAX_MAP_LEN: usize = 128;
const MAX_TOP_LEVEL_KEYS: usize = 64;
const MAX_JSON_DEPTH: usize = 8;
const MAX_TELEMETRY_BYTES: usize = 256 * 1024;
const MAX_PLAYER_COUNT: u16 = u16::MAX;
const MAX_SCORE_VALUE: u32 = u32::MAX;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectAuthPayload {
    pub secondary_key: Option<String>,
}

impl fmt::Debug for ConnectAuthPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectAuthPayload")
            .field(
                "secondary_key",
                &self.secondary_key.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

#[derive(Clone)]
pub struct IdentifyPayload {
    pub hostname: String,
    pub address: String,
    pub port: u16,
    pub accept_token: Option<String>,
}

impl fmt::Debug for IdentifyPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IdentifyPayload")
            .field("hostname", &self.hostname)
            .field("address", &self.address)
            .field("port", &self.port)
            .field(
                "accept_token",
                &self.accept_token.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

#[derive(Debug, Clone)]
pub struct ServerInfoPayload {
    pub s_id: Option<String>,
    pub m: Option<String>,
    pub p: Option<u16>,
    pub mp: Option<u16>,
    pub pt: Option<Value>,
    pub raw: Map<String, Value>,
}

#[derive(Debug, Clone)]
pub struct ServerScorePayload {
    pub s_id: Option<String>,
    pub ct: Option<u32>,
    pub t: Option<u32>,
    pub round: Option<u32>,
    pub raw: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogServerItem {
    pub id: String,
    pub hostname: String,
    pub address: String,
    pub port: u16,
    pub region: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerCatalogResponse {
    pub event: &'static str,
    pub servers: Vec<CatalogServerItem>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentifiedResponse {
    pub event: &'static str,
    #[serde(rename = "sId")]
    pub s_id: String,
    pub status: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct BridgeErrorResponse {
    pub message: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct BridgeStartingEvent<'a> {
    pub event: &'static str,
    #[serde(rename = "sId")]
    pub s_id: &'a str,
    pub status: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct BridgeOverviewInfoEvent<'a> {
    pub event: &'static str,
    #[serde(rename = "sId")]
    pub s_id: &'a str,
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mp: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub m: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pt: Option<&'a Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BridgeOfflineEvent<'a> {
    pub event: &'static str,
    #[serde(rename = "sId")]
    pub s_id: &'a str,
    pub status: &'static str,
    pub p: u16,
    pub mp: u16,
    pub m: &'static str,
    pub timestamp: i64,
}

pub fn has_no_control_chars(value: &str) -> bool {
    !value.bytes().any(|b| b.is_ascii_control())
}

pub fn extract_raw_payload(input: Value) -> Result<Map<String, Value>, &'static str> {
    let parsed = match input {
        Value::String(raw) => serde_json::from_str::<Value>(&raw).map_err(|_| "Invalid JSON")?,
        other => other,
    };

    let unwrapped = match parsed {
        Value::Object(mut obj) => {
            if let Some(inner) = obj.remove("data") {
                match inner {
                    Value::String(raw_inner) => {
                        serde_json::from_str::<Value>(&raw_inner).map_err(|_| "Invalid JSON")?
                    }
                    Value::Object(inner_map) => Value::Object(inner_map),
                    _ => Value::Object(obj),
                }
            } else {
                Value::Object(obj)
            }
        }
        other => other,
    };

    match unwrapped {
        Value::Object(map) => {
            if map.len() > MAX_TOP_LEVEL_KEYS {
                return Err("Payload exceeds maximum key count");
            }
            Ok(map)
        }
        _ => Err("Payload must be a JSON object"),
    }
}

pub fn parse_identify_payload(input: Value) -> Result<IdentifyPayload, &'static str> {
    let map = extract_raw_payload(input)?;
    let hostname = required_clean_text(&map, "hostname", MAX_TEXT_LEN)?;
    let address = required_clean_text(&map, "address", MAX_TEXT_LEN)?;
    let port_val = map.get("port").ok_or("Missing port")?;
    let port = parse_coerced_u16(port_val).ok_or("Invalid port")?;
    if port == 0 {
        return Err("Port must be between 1 and 65535");
    }
    let accept_token = match map.get("acceptToken") {
        None | Some(Value::Null) => None,
        Some(val) => {
            let raw = val.as_str().ok_or("acceptToken must be a string")?;
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.len() > MAX_TEXT_LEN || !has_no_control_chars(trimmed)
            {
                return Err("Invalid acceptToken");
            }
            Some(trimmed.to_owned())
        }
    };

    Ok(IdentifyPayload {
        hostname,
        address,
        port,
        accept_token,
    })
}

pub fn parse_server_info_payload(input: Value) -> Result<ServerInfoPayload, &'static str> {
    let mut map = extract_raw_payload(input)?;
    let s_id = optional_uuid(&map, "sId")?;
    let m = optional_clean_text(&map, "m", MAX_MAP_LEN)?;
    let p = optional_coerced_u16(&map, "p", MAX_PLAYER_COUNT)?;
    let mp = optional_coerced_u16(&map, "mp", MAX_PLAYER_COUNT)?;
    let pt = map.get("pt").cloned();

    if let Some(ref pt_val) = pt {
        validate_json_value(pt_val, 0)?;
        let encoded = serde_json::to_string(pt_val).map_err(|_| "Invalid pt field")?;
        if encoded.len() > MAX_TELEMETRY_BYTES {
            return Err("pt telemetry exceeds size limit");
        }
    }

    if let Some(ref id_val) = s_id {
        map.insert(String::from("sId"), Value::String(id_val.clone()));
    }
    if let Some(ref map_name) = m {
        map.insert(String::from("m"), Value::String(map_name.clone()));
    }
    if let Some(players) = p {
        map.insert(String::from("p"), Value::from(players));
    }
    if let Some(max_players) = mp {
        map.insert(String::from("mp"), Value::from(max_players));
    }

    for (key, val) in &map {
        if !has_no_control_chars(key) {
            return Err("Payload key contains control characters");
        }
        validate_json_value(val, 0)?;
    }

    let serialized_len = serde_json::to_string(&map)
        .map_err(|_| "Invalid payload")?
        .len();
    if serialized_len > MAX_TELEMETRY_BYTES {
        return Err("Payload exceeds size limit");
    }

    Ok(ServerInfoPayload {
        s_id,
        m,
        p,
        mp,
        pt,
        raw: map,
    })
}

pub fn parse_server_score_payload(input: Value) -> Result<ServerScorePayload, &'static str> {
    let mut map = extract_raw_payload(input)?;
    let s_id = optional_uuid(&map, "sId")?;
    let ct = optional_coerced_u32(&map, "ct", MAX_SCORE_VALUE)?;
    let t = optional_coerced_u32(&map, "t", MAX_SCORE_VALUE)?;
    let round = optional_coerced_u32(&map, "round", MAX_SCORE_VALUE)?;

    if let Some(ref id_val) = s_id {
        map.insert(String::from("sId"), Value::String(id_val.clone()));
    }
    if let Some(val) = ct {
        map.insert(String::from("ct"), Value::from(val));
    }
    if let Some(val) = t {
        map.insert(String::from("t"), Value::from(val));
    }
    if let Some(val) = round {
        map.insert(String::from("round"), Value::from(val));
    }

    for (key, val) in &map {
        if !has_no_control_chars(key) {
            return Err("Payload key contains control characters");
        }
        validate_json_value(val, 0)?;
    }

    let serialized_len = serde_json::to_string(&map)
        .map_err(|_| "Invalid payload")?
        .len();
    if serialized_len > MAX_TELEMETRY_BYTES {
        return Err("Payload exceeds size limit");
    }

    Ok(ServerScorePayload {
        s_id,
        ct,
        t,
        round,
        raw: map,
    })
}

fn required_clean_text(
    map: &Map<String, Value>,
    key: &str,
    max_len: usize,
) -> Result<String, &'static str> {
    let raw = map
        .get(key)
        .and_then(Value::as_str)
        .ok_or("Missing required string field")?;
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > max_len || !has_no_control_chars(trimmed) {
        return Err("Invalid string field");
    }
    Ok(trimmed.to_owned())
}

fn optional_clean_text(
    map: &Map<String, Value>,
    key: &str,
    max_len: usize,
) -> Result<Option<String>, &'static str> {
    let Some(val) = map.get(key) else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    let raw = val.as_str().ok_or("Field must be a string")?;
    let trimmed = raw.trim();
    if trimmed.len() > max_len || !has_no_control_chars(trimmed) {
        return Err("Field exceeds length or contains control characters");
    }
    Ok(Some(trimmed.to_owned()))
}

fn optional_uuid(map: &Map<String, Value>, key: &str) -> Result<Option<String>, &'static str> {
    let Some(val) = map.get(key) else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    let raw = val.as_str().ok_or("sId must be a string")?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("sId must not be empty");
    }
    let parsed = Uuid::parse_str(trimmed).map_err(|_| "sId must be a valid UUID")?;
    Ok(Some(parsed.hyphenated().to_string()))
}

fn optional_coerced_u16(
    map: &Map<String, Value>,
    key: &str,
    max: u16,
) -> Result<Option<u16>, &'static str> {
    let Some(val) = map.get(key) else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    let parsed = parse_coerced_u16(val).ok_or("Invalid integer field")?;
    if parsed > max {
        return Err("Integer field exceeds maximum");
    }
    Ok(Some(parsed))
}

fn optional_coerced_u32(
    map: &Map<String, Value>,
    key: &str,
    max: u32,
) -> Result<Option<u32>, &'static str> {
    let Some(val) = map.get(key) else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    let parsed = parse_coerced_u32(val).ok_or("Invalid integer field")?;
    if parsed > max {
        return Err("Integer field exceeds maximum");
    }
    Ok(Some(parsed))
}

fn parse_coerced_u16(val: &Value) -> Option<u16> {
    match val {
        Value::Number(num) => num.as_u64().and_then(|v| u16::try_from(v).ok()),
        Value::String(s) => s.trim().parse::<u16>().ok(),
        _ => None,
    }
}

fn parse_coerced_u32(val: &Value) -> Option<u32> {
    match val {
        Value::Number(num) => num.as_u64().and_then(|v| u32::try_from(v).ok()),
        Value::String(s) => s.trim().parse::<u32>().ok(),
        _ => None,
    }
}

fn validate_json_value(val: &Value, depth: usize) -> Result<(), &'static str> {
    if depth > MAX_JSON_DEPTH {
        return Err("Payload exceeds maximum nesting depth");
    }
    match val {
        Value::String(s) => {
            if !has_no_control_chars(s) {
                return Err("Payload string contains control characters");
            }
            Ok(())
        }
        Value::Array(items) => {
            for item in items {
                validate_json_value(item, depth + 1)?;
            }
            Ok(())
        }
        Value::Object(obj) => {
            for (k, v) in obj {
                if !has_no_control_chars(k) {
                    return Err("Payload object key contains control characters");
                }
                validate_json_value(v, depth + 1)?;
            }
            Ok(())
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => Ok(()),
    }
}
