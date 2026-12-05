use std::collections::HashMap;
use std::fs;

use anyhow::{Context, Result, bail};

use crate::infra::toml_config::{parse_int_field, parse_sections};

#[derive(Clone, Copy, Debug)]
pub struct L1CacheConfig {
    pub app_max_capacity: u64,
    pub app_ttl_secs: u64,
    pub steam_max_capacity: u64,
    pub discord_max_capacity: u64,
    pub faceit_max_capacity: u64,
    pub cs2_item_max_capacity: u64,
    pub vipcore_max_capacity: u64,
    pub player_avatar_max_capacity: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct AuthCacheConfig {
    pub api_key_ttl_secs: i64,
    pub admin_access_ttl_secs: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct SteamCacheConfig {
    pub lookup_ttl_secs: u64,
    pub vanity_ttl_secs: u64,
    pub basic_ttl_secs: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct DiscordCacheConfig {
    pub lookup_ttl_secs: u64,
    pub collectible_ttl_secs: u64,
    pub basic_ttl_secs: u64,
    pub presence_cache_capacity: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct FaceitCacheConfig {
    pub lookup_ttl_secs: u64,
    pub profile_ttl_secs: u64,
    pub basic_ttl_secs: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Cs2CacheConfig {
    pub item_ttl_secs: u64,
    pub meta_ttl_secs: u64,
    pub sync_state_ttl_secs: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct PlayerSyncCacheConfig {
    pub avatar_ttl_secs: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct LoadoutCacheConfig {
    pub ttl_secs: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct CacheSettings {
    pub l1: L1CacheConfig,
    pub auth: AuthCacheConfig,
    pub steam: SteamCacheConfig,
    pub discord: DiscordCacheConfig,
    pub faceit: FaceitCacheConfig,
    pub cs2: Cs2CacheConfig,
    pub player_sync: PlayerSyncCacheConfig,
    pub loadout: LoadoutCacheConfig,
}

impl CacheSettings {
    pub fn from_file(path: &str) -> Result<Self> {
        let content = fs::read_to_string(path)
            .with_context(|| format!("Failed to read cache config file: {path}"))?;
        Self::from_toml_str(&content)
    }

    pub fn from_toml_str(content: &str) -> Result<Self> {
        let mut sections = parse_sections(content, "cache")?;

        let l1 = take_l1(&mut sections)?;
        let auth = take_auth(&mut sections)?;
        let steam = take_steam(&mut sections)?;
        let discord = take_discord(&mut sections)?;
        let faceit = take_faceit(&mut sections)?;
        let cs2 = take_cs2(&mut sections)?;
        let player_sync = take_player_sync(&mut sections)?;
        let loadout = take_loadout(&mut sections)?;

        if let Some(unknown) = sections.keys().next() {
            bail!("Unknown cache config section: [{unknown}]");
        }

        Ok(Self {
            l1,
            auth,
            steam,
            discord,
            faceit,
            cs2,
            player_sync,
            loadout,
        })
    }
}

fn take_l1(sections: &mut HashMap<String, HashMap<String, String>>) -> Result<L1CacheConfig> {
    let mut keys = take_section(sections, "l1")?;
    let cfg = L1CacheConfig {
        app_max_capacity: parse_int_field::<u64, _>(&mut keys, "l1", "app_max_capacity", "cache")?,
        app_ttl_secs: parse_int_field::<u64, _>(&mut keys, "l1", "app_ttl_secs", "cache")?,
        steam_max_capacity: parse_int_field::<u64, _>(
            &mut keys,
            "l1",
            "steam_max_capacity",
            "cache",
        )?,
        discord_max_capacity: parse_int_field::<u64, _>(
            &mut keys,
            "l1",
            "discord_max_capacity",
            "cache",
        )?,
        faceit_max_capacity: parse_int_field::<u64, _>(
            &mut keys,
            "l1",
            "faceit_max_capacity",
            "cache",
        )?,
        cs2_item_max_capacity: parse_int_field::<u64, _>(
            &mut keys,
            "l1",
            "cs2_item_max_capacity",
            "cache",
        )?,
        vipcore_max_capacity: parse_int_field::<u64, _>(
            &mut keys,
            "l1",
            "vipcore_max_capacity",
            "cache",
        )?,
        player_avatar_max_capacity: parse_int_field::<u64, _>(
            &mut keys,
            "l1",
            "player_avatar_max_capacity",
            "cache",
        )?,
    };
    ensure_no_unknown_keys(&keys, "l1")?;
    Ok(cfg)
}

fn take_auth(sections: &mut HashMap<String, HashMap<String, String>>) -> Result<AuthCacheConfig> {
    let mut keys = take_section(sections, "auth")?;
    let cfg = AuthCacheConfig {
        api_key_ttl_secs: parse_int_field::<i64, _>(
            &mut keys,
            "auth",
            "api_key_ttl_secs",
            "cache",
        )?,
        admin_access_ttl_secs: parse_int_field::<i64, _>(
            &mut keys,
            "auth",
            "admin_access_ttl_secs",
            "cache",
        )?,
    };
    ensure_no_unknown_keys(&keys, "auth")?;
    Ok(cfg)
}

fn take_steam(sections: &mut HashMap<String, HashMap<String, String>>) -> Result<SteamCacheConfig> {
    let mut keys = take_section(sections, "steam")?;
    let cfg = SteamCacheConfig {
        lookup_ttl_secs: parse_int_field::<u64, _>(&mut keys, "steam", "lookup_ttl_secs", "cache")?,
        vanity_ttl_secs: parse_int_field::<u64, _>(&mut keys, "steam", "vanity_ttl_secs", "cache")?,
        basic_ttl_secs: parse_int_field::<u64, _>(&mut keys, "steam", "basic_ttl_secs", "cache")?,
    };
    ensure_no_unknown_keys(&keys, "steam")?;
    Ok(cfg)
}

fn take_discord(
    sections: &mut HashMap<String, HashMap<String, String>>,
) -> Result<DiscordCacheConfig> {
    let mut keys = take_section(sections, "discord")?;
    let cfg = DiscordCacheConfig {
        lookup_ttl_secs: parse_int_field::<u64, _>(
            &mut keys,
            "discord",
            "lookup_ttl_secs",
            "cache",
        )?,
        collectible_ttl_secs: parse_int_field::<u64, _>(
            &mut keys,
            "discord",
            "collectible_ttl_secs",
            "cache",
        )?,
        basic_ttl_secs: parse_int_field::<u64, _>(&mut keys, "discord", "basic_ttl_secs", "cache")?,
        presence_cache_capacity: parse_int_field::<u64, _>(
            &mut keys,
            "discord",
            "presence_cache_capacity",
            "cache",
        )?,
    };
    ensure_no_unknown_keys(&keys, "discord")?;
    Ok(cfg)
}

fn take_faceit(
    sections: &mut HashMap<String, HashMap<String, String>>,
) -> Result<FaceitCacheConfig> {
    let mut keys = take_section(sections, "faceit")?;
    let cfg = FaceitCacheConfig {
        lookup_ttl_secs: parse_int_field::<u64, _>(
            &mut keys,
            "faceit",
            "lookup_ttl_secs",
            "cache",
        )?,
        profile_ttl_secs: parse_int_field::<u64, _>(
            &mut keys,
            "faceit",
            "profile_ttl_secs",
            "cache",
        )?,
        basic_ttl_secs: parse_int_field::<u64, _>(&mut keys, "faceit", "basic_ttl_secs", "cache")?,
    };
    ensure_no_unknown_keys(&keys, "faceit")?;
    Ok(cfg)
}

fn take_cs2(sections: &mut HashMap<String, HashMap<String, String>>) -> Result<Cs2CacheConfig> {
    let mut keys = take_section(sections, "cs2")?;
    let cfg = Cs2CacheConfig {
        item_ttl_secs: parse_int_field::<u64, _>(&mut keys, "cs2", "item_ttl_secs", "cache")?,
        meta_ttl_secs: parse_int_field::<u64, _>(&mut keys, "cs2", "meta_ttl_secs", "cache")?,
        sync_state_ttl_secs: parse_int_field::<u64, _>(
            &mut keys,
            "cs2",
            "sync_state_ttl_secs",
            "cache",
        )?,
    };
    ensure_no_unknown_keys(&keys, "cs2")?;
    Ok(cfg)
}

fn take_player_sync(
    sections: &mut HashMap<String, HashMap<String, String>>,
) -> Result<PlayerSyncCacheConfig> {
    let mut keys = take_section(sections, "player_sync")?;
    let cfg = PlayerSyncCacheConfig {
        avatar_ttl_secs: parse_int_field::<u64, _>(
            &mut keys,
            "player_sync",
            "avatar_ttl_secs",
            "cache",
        )?,
    };
    ensure_no_unknown_keys(&keys, "player_sync")?;
    Ok(cfg)
}

fn take_loadout(
    sections: &mut HashMap<String, HashMap<String, String>>,
) -> Result<LoadoutCacheConfig> {
    let mut keys = take_section(sections, "loadout")?;
    let cfg = LoadoutCacheConfig {
        ttl_secs: parse_int_field::<i64, _>(&mut keys, "loadout", "ttl_secs", "cache")?,
    };
    ensure_no_unknown_keys(&keys, "loadout")?;
    Ok(cfg)
}

fn take_section(
    sections: &mut HashMap<String, HashMap<String, String>>,
    section: &str,
) -> Result<HashMap<String, String>> {
    sections
        .remove(section)
        .with_context(|| format!("Missing required cache config section [{section}]"))
}

fn ensure_no_unknown_keys(keys: &HashMap<String, String>, section: &str) -> Result<()> {
    if let Some(unknown_key) = keys.keys().next() {
        bail!("Unknown key '{unknown_key}' in cache config section [{section}]");
    }
    Ok(())
}
