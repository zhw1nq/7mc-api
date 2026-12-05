use std::collections::HashMap;
use std::fs;

use anyhow::{Context, Result, bail};

use crate::infra::toml_config::{parse_field, parse_int_field, parse_sections};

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
    pub cs2_catalog: RateLimitPolicy,
    pub vipcore: RateLimitPolicy,
    pub modes: RateLimitPolicy,
    pub servers: RateLimitPolicy,
    pub admin_access: RateLimitPolicy,
    pub loadout_read: RateLimitPolicy,
    pub loadout_write: RateLimitPolicy,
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
        let mut sections = parse_sections(content, "rate-limit")?;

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
            cs2_catalog: take_policy(&mut sections, "internal.cs2_catalog")?,
            vipcore: take_policy(&mut sections, "internal.vipcore")?,
            modes: take_policy(&mut sections, "internal.modes")?,
            servers: take_policy(&mut sections, "internal.servers")?,
            admin_access: take_policy(&mut sections, "internal.admin_access")?,
            loadout_read: take_policy(&mut sections, "internal.loadout_read")?,
            loadout_write: take_policy(&mut sections, "internal.loadout_write")?,
        };

        if let Some(unknown) = sections.keys().next() {
            bail!("Unknown rate-limit config section: [{unknown}]");
        }

        Ok(Self { public, internal })
    }
}

fn take_policy(
    sections: &mut HashMap<String, HashMap<String, String>>,
    section: &str,
) -> Result<RateLimitPolicy> {
    let mut keys = sections
        .remove(section)
        .with_context(|| format!("Missing required rate-limit section [{section}]"))?;

    let enabled = parse_field::<bool, _>(&mut keys, section, "enabled", "rate-limit")?;
    let per_second = parse_int_field::<u64, _>(&mut keys, section, "per_second", "rate-limit")?;
    let burst_size = parse_int_field::<u32, _>(&mut keys, section, "burst_size", "rate-limit")?;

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

#[cfg(test)]
mod tests {
    use super::RateLimitSettings;

    #[test]
    fn parses_project_rate_limits_toml_without_errors() {
        let raw = include_str!("../../config/rate-limits.toml");
        RateLimitSettings::from_toml_str(raw).unwrap();
    }
}
