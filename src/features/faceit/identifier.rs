#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FaceitIdentifierKind {
    Guid,
    SteamId64,
    Nickname,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedFaceitIdentifier {
    pub kind: FaceitIdentifierKind,
    pub value: String,
}

pub fn classify_faceit_identifier(raw: &str) -> ResolvedFaceitIdentifier {
    let cleaned = raw.trim();

    if is_steam_id64(cleaned) {
        return ResolvedFaceitIdentifier {
            kind: FaceitIdentifierKind::SteamId64,
            value: cleaned.to_owned(),
        };
    }

    if let Some(nickname) = extract_faceit_url_nickname(cleaned) {
        return ResolvedFaceitIdentifier {
            kind: FaceitIdentifierKind::Nickname,
            value: nickname,
        };
    }

    if is_uuid(cleaned) {
        return ResolvedFaceitIdentifier {
            kind: FaceitIdentifierKind::Guid,
            value: cleaned.to_ascii_lowercase(),
        };
    }

    ResolvedFaceitIdentifier {
        kind: FaceitIdentifierKind::Nickname,
        value: cleaned.to_owned(),
    }
}

fn is_steam_id64(input: &str) -> bool {
    input.len() == 17 && input.bytes().all(|b| b.is_ascii_digit())
}

fn is_uuid(input: &str) -> bool {
    let bytes = input.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (idx, byte) in bytes.iter().enumerate() {
        if matches!(idx, 8 | 13 | 18 | 23) {
            if *byte != b'-' {
                return false;
            }
        } else if !byte.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

fn extract_faceit_url_nickname(input: &str) -> Option<String> {
    let without_scheme = input
        .strip_prefix("https://")
        .or_else(|| input.strip_prefix("http://"))?;

    let (host, rest) = without_scheme.split_once('/')?;
    let host_lower = host.to_ascii_lowercase();
    if host_lower != "faceit.com" && host_lower != "www.faceit.com" {
        return None;
    }

    let path = rest.split(['?', '#']).next().unwrap_or("");
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

    let raw_nick = if segments.len() >= 2 && segments[0].eq_ignore_ascii_case("players") {
        segments[1]
    } else if segments.len() >= 3
        && segments[0].len() == 2
        && segments[0].bytes().all(|b| b.is_ascii_alphabetic())
        && segments[1].eq_ignore_ascii_case("players")
    {
        segments[2]
    } else {
        return None;
    };

    let decoded = percent_decode(raw_nick);
    if decoded.is_empty() {
        None
    } else {
        Some(decoded)
    }
}

pub fn percent_encode_segment(input: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(*byte as char);
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut idx = 0;

    while idx < bytes.len() {
        if bytes[idx] == b'%'
            && idx + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[idx + 1]), hex_nibble(bytes[idx + 2]))
        {
            decoded.push((hi << 4) | lo);
            idx += 3;
            continue;
        }
        decoded.push(bytes[idx]);
        idx += 1;
    }

    String::from_utf8_lossy(&decoded).into_owned()
}

const fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub fn format_map_name(raw_map: Option<&str>) -> Option<String> {
    let raw = raw_map.map(str::trim).filter(|s| !s.is_empty())?;
    let lower = raw.to_ascii_lowercase();
    let clean = lower.strip_prefix("de_").unwrap_or(&lower);
    let formatted = match clean {
        "mirage" => String::from("Mirage"),
        "inferno" => String::from("Inferno"),
        "dust2" | "dust_2" => String::from("Dust II"),
        "nuke" => String::from("Nuke"),
        "ancient" => String::from("Ancient"),
        "anubis" => String::from("Anubis"),
        "vertigo" => String::from("Vertigo"),
        "overpass" => String::from("Overpass"),
        "train" => String::from("Train"),
        other => {
            let mut chars = other.chars();
            let first = chars.next()?;
            let mut out = String::new();
            for ch in first.to_uppercase() {
                out.push(ch);
            }
            out.push_str(chars.as_str());
            out
        }
    };
    Some(formatted)
}

pub fn normalize_faceit_region(region: Option<&str>, country: Option<&str>) -> Option<String> {
    if let Some(raw_region) = region.map(str::trim).filter(|s| !s.is_empty()) {
        let upper = raw_region.to_ascii_uppercase();
        return Some(match upper.as_str() {
            "SEA" | "ASIA" | "SOUTHEAST_ASIA" => String::from("SEA"),
            "EU" | "EUROPE" => String::from("EU"),
            "NA" | "US" | "NORTH_AMERICA" => String::from("NA"),
            "SA" | "SOUTH_AMERICA" => String::from("SA"),
            "OCE" | "OCEANIA" => String::from("OCE"),
            _ => upper,
        });
    }

    let raw_country = country
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_ascii_uppercase();

    match raw_country.as_str() {
        "VN" | "TH" | "SG" | "MY" | "ID" | "PH" | "CN" | "JP" | "KR" | "TW" | "HK" | "IN"
        | "KH" | "LA" | "MM" => Some(String::from("SEA")),
        "US" | "CA" | "MX" => Some(String::from("NA")),
        "BR" | "AR" | "CL" | "PE" | "CO" | "UY" | "PY" | "BO" | "EC" | "VE" => {
            Some(String::from("SA"))
        }
        "AU" | "NZ" => Some(String::from("OCE")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FaceitIdentifierKind, classify_faceit_identifier, format_map_name, normalize_faceit_region,
    };

    #[test]
    fn classifies_steamid64_uuid_url_and_nickname() {
        let steam = classify_faceit_identifier("76561198028175941");
        assert_eq!(steam.kind, FaceitIdentifierKind::SteamId64);
        assert_eq!(steam.value, "76561198028175941");

        let guid = classify_faceit_identifier("123E4567-E89B-12D3-A456-426614174000");
        assert_eq!(guid.kind, FaceitIdentifierKind::Guid);
        assert_eq!(guid.value, "123e4567-e89b-12d3-a456-426614174000");

        let url = classify_faceit_identifier("https://www.faceit.com/en/players/donk666?tab=stats");
        assert_eq!(url.kind, FaceitIdentifierKind::Nickname);
        assert_eq!(url.value, "donk666");

        let nick = classify_faceit_identifier("  m0NESY  ");
        assert_eq!(nick.kind, FaceitIdentifierKind::Nickname);
        assert_eq!(nick.value, "m0NESY");
    }

    #[test]
    fn formats_map_names_and_regions() {
        assert_eq!(
            format_map_name(Some("de_dust2")).as_deref(),
            Some("Dust II")
        );
        assert_eq!(
            format_map_name(Some("de_mirage")).as_deref(),
            Some("Mirage")
        );
        assert_eq!(format_map_name(None), None);

        assert_eq!(
            normalize_faceit_region(Some("europe"), None).as_deref(),
            Some("EU")
        );
        assert_eq!(
            normalize_faceit_region(None, Some("vn")).as_deref(),
            Some("SEA")
        );
        assert_eq!(normalize_faceit_region(None, None), None);
    }
}
