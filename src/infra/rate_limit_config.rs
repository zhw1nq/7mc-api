use std::collections::HashMap;
use std::fs;

use anyhow::{Context, Result, bail};

#[derive(Clone, Copy, Debug)]
pub struct RateLimitPolicy {
    pub enabled: bool,
    pub per_second: u64,
    pub burst_size: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct PublicRateLimits {
    pub steam: RateLimitPolicy,
    pub steam_avatar: RateLimitPolicy,
    pub discord: RateLimitPolicy,
    pub discord_avatar: RateLimitPolicy,
    pub faceit: RateLimitPolicy,
    pub faceit_avatar: RateLimitPolicy,
}

#[derive(Clone, Copy, Debug)]
pub struct InternalRateLimits {
    pub basic_steam: RateLimitPolicy,
    pub steam: RateLimitPolicy,
    pub steam_avatar: RateLimitPolicy,
    pub basic_discord: RateLimitPolicy,
    pub discord: RateLimitPolicy,
    pub discord_avatar: RateLimitPolicy,
    pub basic_faceit: RateLimitPolicy,
    pub faceit: RateLimitPolicy,
    pub faceit_avatar: RateLimitPolicy,
}

#[derive(Clone, Copy, Debug)]
pub struct RateLimitSettings {
    pub public: PublicRateLimits,
    pub internal: InternalRateLimits,
}

impl RateLimitSettings {
    pub fn from_file(path: &str) -> Result<Self> {
        let content = fs::read_to_string(path)
            .with_context(|| format!("Failed to read rate-limit config file: {path}"))?;
        Self::from_toml_str(&content)
    }

    pub fn from_toml_str(content: &str) -> Result<Self> {
        let mut sections = parse_sections(content)?;

        let public = PublicRateLimits {
            steam: take_policy(&mut sections, "public.steam")?,
            steam_avatar: take_policy(&mut sections, "public.steam_avatar")?,
            discord: take_policy(&mut sections, "public.discord")?,
            discord_avatar: take_policy(&mut sections, "public.discord_avatar")?,
            faceit: take_policy(&mut sections, "public.faceit")?,
            faceit_avatar: take_policy(&mut sections, "public.faceit_avatar")?,
        };
        let internal = InternalRateLimits {
            basic_steam: take_policy(&mut sections, "internal.basic_steam")?,
            steam: take_policy(&mut sections, "internal.steam")?,
            steam_avatar: take_policy(&mut sections, "internal.steam_avatar")?,
            basic_discord: take_policy(&mut sections, "internal.basic_discord")?,
            discord: take_policy(&mut sections, "internal.discord")?,
            discord_avatar: take_policy(&mut sections, "internal.discord_avatar")?,
            basic_faceit: take_policy(&mut sections, "internal.basic_faceit")?,
            faceit: take_policy(&mut sections, "internal.faceit")?,
            faceit_avatar: take_policy(&mut sections, "internal.faceit_avatar")?,
        };

        if let Some(unknown) = sections.keys().next() {
            bail!("Unknown rate-limit config section: [{unknown}]");
        }

        Ok(Self { public, internal })
    }
}

fn parse_sections(content: &str) -> Result<HashMap<String, HashMap<String, String>>> {
    let mut sections: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut current_section: Option<String> = None;

    for (line_idx, raw_line) in content.lines().enumerate() {
        let line_num = line_idx + 1;
        let line = raw_line.split('#').next().map_or("", str::trim);
        if line.is_empty() {
            continue;
        }

        if line.starts_with('[') && line.ends_with(']') {
            let section_name = line[1..line.len() - 1].trim();
            if section_name.is_empty() {
                bail!("Empty section header at line {line_num}");
            }
            if sections.contains_key(section_name) {
                bail!("Duplicate rate-limit section [{section_name}] at line {line_num}");
            }
            sections.insert(section_name.to_owned(), HashMap::new());
            current_section = Some(section_name.to_owned());
            continue;
        }

        let Some(ref section_name) = current_section else {
            bail!("Key-value entry outside section at line {line_num}");
        };
        let Some((raw_key, raw_val)) = line.split_once('=') else {
            bail!("Invalid line in rate-limit config at line {line_num}: {line}");
        };

        let key = raw_key.trim();
        let val = raw_val.trim();
        if key.is_empty() || val.is_empty() {
            bail!("Empty key or value in rate-limit config at line {line_num}");
        }

        let entries = sections
            .get_mut(section_name)
            .with_context(|| format!("Missing section state for [{section_name}]"))?;
        if entries.insert(key.to_owned(), val.to_owned()).is_some() {
            bail!("Duplicate key '{key}' in [{section_name}] at line {line_num}");
        }
    }

    Ok(sections)
}

fn take_policy(
    sections: &mut HashMap<String, HashMap<String, String>>,
    section: &str,
) -> Result<RateLimitPolicy> {
    let mut keys = sections
        .remove(section)
        .with_context(|| format!("Missing required rate-limit section [{section}]"))?;

    let enabled = parse_field::<bool>(&mut keys, section, "enabled")?;
    let per_second = parse_int_field::<u64>(&mut keys, section, "per_second")?;
    let burst_size = parse_int_field::<u32>(&mut keys, section, "burst_size")?;

    if let Some(unknown_key) = keys.keys().next() {
        bail!("Unknown key '{unknown_key}' in rate-limit section [{section}]");
    }

    if enabled && (per_second == 0 || burst_size == 0) {
        bail!("Enabled rate-limit policy [{section}] requires per_second > 0 and burst_size > 0");
    }

    Ok(RateLimitPolicy {
        enabled,
        per_second,
        burst_size,
    })
}

fn parse_field<T: std::str::FromStr>(
    keys: &mut HashMap<String, String>,
    section: &str,
    field: &str,
) -> Result<T>
where
    <T as std::str::FromStr>::Err: std::fmt::Display,
{
    let raw = keys
        .remove(field)
        .with_context(|| format!("Missing key '{field}' in rate-limit section [{section}]"))?;
    raw.parse::<T>().map_err(|err| {
        anyhow::anyhow!("Invalid '{field}' in rate-limit section [{section}] ('{raw}'): {err}")
    })
}

fn parse_int_field<T: std::str::FromStr>(
    keys: &mut HashMap<String, String>,
    section: &str,
    field: &str,
) -> Result<T>
where
    <T as std::str::FromStr>::Err: std::fmt::Display,
{
    let raw = keys
        .remove(field)
        .with_context(|| format!("Missing key '{field}' in rate-limit section [{section}]"))?;
    let clean = raw.replace('_', "");
    clean.parse::<T>().map_err(|err| {
        anyhow::anyhow!("Invalid '{field}' in rate-limit section [{section}] ('{raw}'): {err}")
    })
}
