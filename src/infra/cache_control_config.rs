use std::collections::HashMap;
use std::fs;

use anyhow::{Context, Result, bail};

use crate::infra::toml_config::{parse_field, parse_int_field, parse_sections};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheVisibility {
    Public,
    Private,
}

impl CacheVisibility {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Private => "private",
        }
    }
}

#[derive(Clone, Debug)]
pub struct CacheControlPolicy {
    pub enabled: bool,
    pub visibility: CacheVisibility,
    pub max_age_secs: u64,
    pub s_maxage_secs: u64,
    pub stale_while_revalidate_secs: u64,
}

impl CacheControlPolicy {
    pub fn header_value(&self) -> String {
        if !self.enabled {
            return String::from("no-store");
        }

        let mut parts = vec![
            String::from(self.visibility.as_str()),
            format!("max-age={}", self.max_age_secs),
        ];

        if self.visibility == CacheVisibility::Public && self.s_maxage_secs > 0 {
            parts.push(format!("s-maxage={}", self.s_maxage_secs));
        }

        if self.stale_while_revalidate_secs > 0 {
            parts.push(format!(
                "stale-while-revalidate={}",
                self.stale_while_revalidate_secs
            ));
        }

        parts.join(", ")
    }
}

#[derive(Clone, Debug)]
pub struct MediaCacheControl {
    pub steam_avatar: CacheControlPolicy,
    pub discord_avatar: CacheControlPolicy,
    pub faceit_avatar: CacheControlPolicy,
    pub player_avatar: CacheControlPolicy,
}

#[derive(Clone, Debug)]
pub struct JsonCacheControl {
    pub basic_steam: CacheControlPolicy,
    pub steam: CacheControlPolicy,
    pub steam_avatar: CacheControlPolicy,
    pub basic_discord: CacheControlPolicy,
    pub discord: CacheControlPolicy,
    pub discord_avatar: CacheControlPolicy,
    pub basic_faceit: CacheControlPolicy,
    pub faceit: CacheControlPolicy,
    pub faceit_avatar: CacheControlPolicy,
    pub cs2_catalog: CacheControlPolicy,
    pub cs2_admin: CacheControlPolicy,
}

#[derive(Clone, Debug)]
pub struct CacheControlSettings {
    pub media: MediaCacheControl,
    pub json: JsonCacheControl,
}

impl CacheControlSettings {
    pub fn from_file(path: &str) -> Result<Self> {
        let content = fs::read_to_string(path)
            .with_context(|| format!("Failed to read cache-control config file: {path}"))?;
        Self::from_toml_str(&content)
    }

    pub fn from_toml_str(content: &str) -> Result<Self> {
        let mut sections = parse_sections(content, "cache-control")?;

        let media = MediaCacheControl {
            steam_avatar: take_policy(&mut sections, "media.steam_avatar")?,
            discord_avatar: take_policy(&mut sections, "media.discord_avatar")?,
            faceit_avatar: take_policy(&mut sections, "media.faceit_avatar")?,
            player_avatar: take_policy(&mut sections, "media.player_avatar")?,
        };
        let json = JsonCacheControl {
            basic_steam: take_policy(&mut sections, "json.basic_steam")?,
            steam: take_policy(&mut sections, "json.steam")?,
            steam_avatar: take_policy(&mut sections, "json.steam_avatar")?,
            basic_discord: take_policy(&mut sections, "json.basic_discord")?,
            discord: take_policy(&mut sections, "json.discord")?,
            discord_avatar: take_policy(&mut sections, "json.discord_avatar")?,
            basic_faceit: take_policy(&mut sections, "json.basic_faceit")?,
            faceit: take_policy(&mut sections, "json.faceit")?,
            faceit_avatar: take_policy(&mut sections, "json.faceit_avatar")?,
            cs2_catalog: take_policy(&mut sections, "json.cs2_catalog")?,
            cs2_admin: take_policy(&mut sections, "json.cs2_admin")?,
        };

        if let Some(unknown) = sections.keys().next() {
            bail!("Unknown cache-control config section: [{unknown}]");
        }

        Ok(Self { media, json })
    }
}

fn take_policy(
    sections: &mut HashMap<String, HashMap<String, String>>,
    section: &str,
) -> Result<CacheControlPolicy> {
    let mut keys = sections
        .remove(section)
        .with_context(|| format!("Missing required cache-control section [{section}]"))?;

    let enabled = parse_field::<bool, _>(&mut keys, section, "enabled", "cache-control")?;
    let visibility_raw = keys.remove("visibility").with_context(|| {
        format!("Missing key 'visibility' in cache-control section [{section}]")
    })?;
    let visibility = parse_visibility(&visibility_raw, section)?;
    let max_age_secs =
        parse_int_field::<u64, _>(&mut keys, section, "max_age_secs", "cache-control")?;
    let s_maxage_secs =
        parse_int_field::<u64, _>(&mut keys, section, "s_maxage_secs", "cache-control")?;
    let stale_while_revalidate_secs = parse_int_field::<u64, _>(
        &mut keys,
        section,
        "stale_while_revalidate_secs",
        "cache-control",
    )?;

    if let Some(unknown_key) = keys.keys().next() {
        bail!("Unknown key '{unknown_key}' in cache-control section [{section}]");
    }

    Ok(CacheControlPolicy {
        enabled,
        visibility,
        max_age_secs,
        s_maxage_secs,
        stale_while_revalidate_secs,
    })
}

fn parse_visibility(raw: &str, section: &str) -> Result<CacheVisibility> {
    let clean = raw.trim().trim_matches('"').to_ascii_lowercase();
    match clean.as_str() {
        "public" => Ok(CacheVisibility::Public),
        "private" => Ok(CacheVisibility::Private),
        _ => bail!(
            "Invalid 'visibility' in cache-control section [{section}] ('{raw}'): expected public or private"
        ),
    }
}
