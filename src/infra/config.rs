use anyhow::{Context, Result, bail};

use crate::infra::cache_control_config::CacheControlSettings;
use crate::infra::rate_limit_config::RateLimitSettings;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AppMode {
    Public,
    Internal,
    Server,
}

impl AppMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Internal => "internal",
            Self::Server => "server",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SteamSettings {
    pub api_key: Option<String>,
    pub api_base_url: &'static str,
    pub community_base_url: &'static str,
    pub default_avatar_hash: &'static str,
    pub lookup_cache_ttl_secs: u64,
    pub vanity_cache_ttl_secs: u64,
    pub basic_cache_ttl_secs: u64,
    pub local_concurrency: usize,
    pub global_concurrency: u64,
    pub semaphore_ttl_secs: i64,
    pub request_timeout_ms: u64,
    pub max_retries: u32,
    pub retry_base_delay_ms: u64,
    pub circuit_breaker_threshold: u32,
    pub circuit_breaker_cooldown_ms: u64,
}

impl SteamSettings {
    fn from_build_env(api_key: Option<String>) -> Result<Self> {
        Ok(Self {
            api_key,
            api_base_url: env!("STEAM_API_BASE_URL"),
            community_base_url: env!("STEAM_COMMUNITY_BASE_URL"),
            default_avatar_hash: env!("STEAM_DEFAULT_AVATAR_HASH"),
            lookup_cache_ttl_secs: parse_compile_u64(
                "STEAM_LOOKUP_CACHE_TTL_SECS",
                env!("STEAM_LOOKUP_CACHE_TTL_SECS"),
            )?,
            vanity_cache_ttl_secs: parse_compile_u64(
                "STEAM_VANITY_CACHE_TTL_SECS",
                env!("STEAM_VANITY_CACHE_TTL_SECS"),
            )?,
            basic_cache_ttl_secs: parse_compile_u64(
                "STEAM_BASIC_CACHE_TTL_SECS",
                env!("STEAM_BASIC_CACHE_TTL_SECS"),
            )?,
            local_concurrency: usize::try_from(parse_compile_u64(
                "STEAM_LOCAL_CONCURRENCY",
                env!("STEAM_LOCAL_CONCURRENCY"),
            )?)?,
            global_concurrency: parse_compile_u64(
                "STEAM_GLOBAL_CONCURRENCY",
                env!("STEAM_GLOBAL_CONCURRENCY"),
            )?,
            semaphore_ttl_secs: i64::try_from(parse_compile_u64(
                "STEAM_SEMAPHORE_TTL_SECS",
                env!("STEAM_SEMAPHORE_TTL_SECS"),
            )?)?,
            request_timeout_ms: parse_compile_u64(
                "STEAM_REQUEST_TIMEOUT_MS",
                env!("STEAM_REQUEST_TIMEOUT_MS"),
            )?,
            max_retries: u32::try_from(parse_compile_u64(
                "STEAM_MAX_RETRIES",
                env!("STEAM_MAX_RETRIES"),
            )?)?,
            retry_base_delay_ms: parse_compile_u64(
                "STEAM_RETRY_BASE_DELAY_MS",
                env!("STEAM_RETRY_BASE_DELAY_MS"),
            )?,
            circuit_breaker_threshold: u32::try_from(parse_compile_u64(
                "STEAM_CIRCUIT_BREAKER_THRESHOLD",
                env!("STEAM_CIRCUIT_BREAKER_THRESHOLD"),
            )?)?,
            circuit_breaker_cooldown_ms: parse_compile_u64(
                "STEAM_CIRCUIT_BREAKER_COOLDOWN_MS",
                env!("STEAM_CIRCUIT_BREAKER_COOLDOWN_MS"),
            )?,
        })
    }
}

#[derive(Clone, Debug)]
pub struct DiscordSettings {
    pub selfbot_token: Option<String>,
    pub bot_token: Option<String>,
    pub guild_id: Option<String>,
    pub gateway_enabled: bool,
    pub api_base_url: &'static str,
    pub cdn_base_url: &'static str,
    pub lookup_cache_ttl_secs: u64,
    pub collectible_cache_ttl_secs: u64,
    pub basic_cache_ttl_secs: u64,
    pub local_concurrency: usize,
    pub global_concurrency: u64,
    pub semaphore_ttl_secs: i64,
    pub request_timeout_ms: u64,
    pub max_retries: u32,
    pub retry_base_delay_ms: u64,
    pub circuit_breaker_threshold: u32,
    pub circuit_breaker_cooldown_ms: u64,
    pub presence_cache_capacity: u64,
}

impl DiscordSettings {
    fn from_build_env(
        selfbot_token: Option<String>,
        bot_token: Option<String>,
        guild_id: Option<String>,
        gateway_enabled: bool,
    ) -> Result<Self> {
        Ok(Self {
            selfbot_token,
            bot_token,
            guild_id,
            gateway_enabled,
            api_base_url: env!("DISCORD_API_BASE_URL"),
            cdn_base_url: env!("DISCORD_CDN_BASE_URL"),
            lookup_cache_ttl_secs: parse_compile_u64(
                "DISCORD_LOOKUP_CACHE_TTL_SECS",
                env!("DISCORD_LOOKUP_CACHE_TTL_SECS"),
            )?,
            collectible_cache_ttl_secs: parse_compile_u64(
                "DISCORD_COLLECTIBLE_CACHE_TTL_SECS",
                env!("DISCORD_COLLECTIBLE_CACHE_TTL_SECS"),
            )?,
            basic_cache_ttl_secs: parse_compile_u64(
                "DISCORD_BASIC_CACHE_TTL_SECS",
                env!("DISCORD_BASIC_CACHE_TTL_SECS"),
            )?,
            local_concurrency: usize::try_from(parse_compile_u64(
                "DISCORD_LOCAL_CONCURRENCY",
                env!("DISCORD_LOCAL_CONCURRENCY"),
            )?)?,
            global_concurrency: parse_compile_u64(
                "DISCORD_GLOBAL_CONCURRENCY",
                env!("DISCORD_GLOBAL_CONCURRENCY"),
            )?,
            semaphore_ttl_secs: i64::try_from(parse_compile_u64(
                "DISCORD_SEMAPHORE_TTL_SECS",
                env!("DISCORD_SEMAPHORE_TTL_SECS"),
            )?)?,
            request_timeout_ms: parse_compile_u64(
                "DISCORD_REQUEST_TIMEOUT_MS",
                env!("DISCORD_REQUEST_TIMEOUT_MS"),
            )?,
            max_retries: u32::try_from(parse_compile_u64(
                "DISCORD_MAX_RETRIES",
                env!("DISCORD_MAX_RETRIES"),
            )?)?,
            retry_base_delay_ms: parse_compile_u64(
                "DISCORD_RETRY_BASE_DELAY_MS",
                env!("DISCORD_RETRY_BASE_DELAY_MS"),
            )?,
            circuit_breaker_threshold: u32::try_from(parse_compile_u64(
                "DISCORD_CIRCUIT_BREAKER_THRESHOLD",
                env!("DISCORD_CIRCUIT_BREAKER_THRESHOLD"),
            )?)?,
            circuit_breaker_cooldown_ms: parse_compile_u64(
                "DISCORD_CIRCUIT_BREAKER_COOLDOWN_MS",
                env!("DISCORD_CIRCUIT_BREAKER_COOLDOWN_MS"),
            )?,
            presence_cache_capacity: parse_compile_u64(
                "DISCORD_PRESENCE_CACHE_CAPACITY",
                env!("DISCORD_PRESENCE_CACHE_CAPACITY"),
            )?,
        })
    }
}

#[derive(Clone, Debug)]
pub struct FaceitSettings {
    pub api_key: Option<String>,
    pub api_base_url: &'static str,
    pub lookup_cache_ttl_secs: u64,
    pub profile_cache_ttl_secs: u64,
    pub stats_cache_ttl_secs: u64,
    pub basic_cache_ttl_secs: u64,
    pub local_concurrency: usize,
    pub global_concurrency: u64,
    pub semaphore_ttl_secs: i64,
    pub request_timeout_ms: u64,
    pub max_retries: u32,
    pub retry_base_delay_ms: u64,
    pub circuit_breaker_threshold: u32,
    pub circuit_breaker_cooldown_ms: u64,
    pub recent_matches_limit: usize,
    pub history_default_limit: usize,
}

impl FaceitSettings {
    fn from_build_env(api_key: Option<String>) -> Result<Self> {
        Ok(Self {
            api_key,
            api_base_url: env!("FACEIT_API_BASE_URL"),
            lookup_cache_ttl_secs: parse_compile_u64(
                "FACEIT_LOOKUP_CACHE_TTL_SECS",
                env!("FACEIT_LOOKUP_CACHE_TTL_SECS"),
            )?,
            profile_cache_ttl_secs: parse_compile_u64(
                "FACEIT_PROFILE_CACHE_TTL_SECS",
                env!("FACEIT_PROFILE_CACHE_TTL_SECS"),
            )?,
            stats_cache_ttl_secs: parse_compile_u64(
                "FACEIT_STATS_CACHE_TTL_SECS",
                env!("FACEIT_STATS_CACHE_TTL_SECS"),
            )?,
            basic_cache_ttl_secs: parse_compile_u64(
                "FACEIT_BASIC_CACHE_TTL_SECS",
                env!("FACEIT_BASIC_CACHE_TTL_SECS"),
            )?,
            local_concurrency: usize::try_from(parse_compile_u64(
                "FACEIT_LOCAL_CONCURRENCY",
                env!("FACEIT_LOCAL_CONCURRENCY"),
            )?)?,
            global_concurrency: parse_compile_u64(
                "FACEIT_GLOBAL_CONCURRENCY",
                env!("FACEIT_GLOBAL_CONCURRENCY"),
            )?,
            semaphore_ttl_secs: i64::try_from(parse_compile_u64(
                "FACEIT_SEMAPHORE_TTL_SECS",
                env!("FACEIT_SEMAPHORE_TTL_SECS"),
            )?)?,
            request_timeout_ms: parse_compile_u64(
                "FACEIT_REQUEST_TIMEOUT_MS",
                env!("FACEIT_REQUEST_TIMEOUT_MS"),
            )?,
            max_retries: u32::try_from(parse_compile_u64(
                "FACEIT_MAX_RETRIES",
                env!("FACEIT_MAX_RETRIES"),
            )?)?,
            retry_base_delay_ms: parse_compile_u64(
                "FACEIT_RETRY_BASE_DELAY_MS",
                env!("FACEIT_RETRY_BASE_DELAY_MS"),
            )?,
            circuit_breaker_threshold: u32::try_from(parse_compile_u64(
                "FACEIT_CIRCUIT_BREAKER_THRESHOLD",
                env!("FACEIT_CIRCUIT_BREAKER_THRESHOLD"),
            )?)?,
            circuit_breaker_cooldown_ms: parse_compile_u64(
                "FACEIT_CIRCUIT_BREAKER_COOLDOWN_MS",
                env!("FACEIT_CIRCUIT_BREAKER_COOLDOWN_MS"),
            )?,
            recent_matches_limit: usize::try_from(parse_compile_u64(
                "FACEIT_RECENT_MATCHES_LIMIT",
                env!("FACEIT_RECENT_MATCHES_LIMIT"),
            )?)?,
            history_default_limit: usize::try_from(parse_compile_u64(
                "FACEIT_HISTORY_DEFAULT_LIMIT",
                env!("FACEIT_HISTORY_DEFAULT_LIMIT"),
            )?)?,
        })
    }
}

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub app_env: String,
    pub prod_env: String,
    pub app_modes: Vec<AppMode>,
    pub app_host: String,
    pub app_port: u16,
    pub app_name: String,
    pub app_version: String,
    pub app_description: String,
    pub community_name: String,
    #[allow(dead_code)]
    pub app_url: String,
    pub powered_by: &'static str,
    pub cors_origins: Vec<String>,
    pub database_url: String,
    pub database_max_connections: u32,
    pub redis_url: String,
    pub redis_key_prefix: String,
    pub redis_pool_size: usize,
    pub jwt_access_secret: String,
    pub jwt_issuer: String,
    pub auth_dev_skip: bool,
    pub api_server_key: String,
    pub rate_limits: RateLimitSettings,
    pub cache_control: CacheControlSettings,
    pub swagger_enabled: bool,
    pub steam: SteamSettings,
    pub discord: DiscordSettings,
    pub faceit: FaceitSettings,
}

impl AppConfig {
    pub fn from_env() -> Result<Self> {
        load_env_files();

        let app_env = require_env("APP_ENV")?;
        let app_modes = parse_app_modes(&require_env("APP_MODES")?)?;
        let app_host = require_env("APP_HOST")?;
        let app_port = parse_required::<u16>("APP_PORT")?;
        let app_name = require_env("APP_NAME")?;
        let app_url = require_env("APP_URL")?;
        let cors_raw = require_env("CORS_ORIGINS")?;
        let database_url = require_env("DATABASE_URL")?;
        let database_max_connections = parse_required::<u32>("DATABASE_MAX_CONNECTIONS")?;
        let redis_url = require_env("REDIS_URL")?;
        validate_redis_url(&redis_url)?;
        let redis_key_prefix = require_env("REDIS_KEY_PREFIX")?;
        let redis_pool_size = parse_required::<usize>("REDIS_POOL_SIZE")?;
        let jwt_access_secret = require_env("JWT_ACCESS_SECRET")?;
        let jwt_issuer = require_env("JWT_ISSUER")?;
        let auth_dev_skip = parse_required::<bool>("AUTH_DEV_SKIP")?;
        let api_server_key = require_env("API_SERVER_KEY")?;
        let rate_limit_config_path = require_env("RATE_LIMIT_CONFIG_PATH")?;
        let rate_limits = RateLimitSettings::from_file(&rate_limit_config_path)?;
        let cache_control_config_path = require_env("CACHE_CONTROL_CONFIG_PATH")?;
        let cache_control = CacheControlSettings::from_file(&cache_control_config_path)?;
        let swagger_enabled = parse_required::<bool>("SWAGGER_ENABLED")?;
        let steam_api_key = parse_optional_env("STEAM_API_KEY");
        let faceit_api_key = parse_optional_env("FACEIT_API_KEY");
        let discord_selfbot_token = parse_optional_env("DISCORD_SELFBOT_TOKEN");
        let discord_bot_token = parse_optional_env("DISCORD_BOT_TOKEN");
        let discord_guild_id = parse_optional_env("DISCORD_GUILD_ID");
        let discord_gateway_enabled = parse_required::<bool>("DISCORD_GATEWAY_ENABLED")?;

        let cors_origins: Vec<String> = cors_raw
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();

        if cors_origins.is_empty() {
            bail!("CORS_ORIGINS must contain at least one origin");
        }

        let prod_env = String::from(env!("APP_PROD_ENV"));
        if app_env == prod_env && auth_dev_skip {
            bail!("AUTH_DEV_SKIP must be false in production");
        }
        if app_env == prod_env && api_server_key.len() < 16 {
            bail!("API_SERVER_KEY must be at least 16 characters in production");
        }
        if app_env == prod_env && cors_origins.iter().any(|origin| origin.contains('*')) {
            bail!("CORS_ORIGINS must not contain wildcard '*' in production");
        }

        let steam = SteamSettings::from_build_env(steam_api_key)?;
        let discord = DiscordSettings::from_build_env(
            discord_selfbot_token,
            discord_bot_token,
            discord_guild_id,
            discord_gateway_enabled,
        )?;
        let faceit = FaceitSettings::from_build_env(faceit_api_key)?;

        Ok(Self {
            app_env,
            prod_env,
            app_modes,
            app_host,
            app_port,
            app_name,
            app_version: String::from(env!("CARGO_PKG_VERSION")),
            app_description: String::from(env!("CARGO_PKG_DESCRIPTION")),
            community_name: String::from(env!("APP_COMMUNITY")),
            app_url,
            powered_by: env!("APP_SHORT_NAME"),
            cors_origins,
            database_url,
            database_max_connections,
            redis_url,
            redis_key_prefix,
            redis_pool_size,
            jwt_access_secret,
            jwt_issuer,
            auth_dev_skip,
            api_server_key,
            rate_limits,
            cache_control,
            swagger_enabled,
            steam,
            discord,
            faceit,
        })
    }

    pub fn is_production(&self) -> bool {
        self.app_env == self.prod_env
    }

    pub fn is_public(&self) -> bool {
        self.app_modes.contains(&AppMode::Public)
    }

    pub fn is_internal(&self) -> bool {
        self.app_modes.contains(&AppMode::Internal)
    }

    pub fn is_server(&self) -> bool {
        self.app_modes.contains(&AppMode::Server)
    }

    pub fn mode_labels(&self) -> Vec<String> {
        self.app_modes
            .iter()
            .map(|mode| mode.as_str().to_owned())
            .collect()
    }

    pub fn bind_addr(&self) -> String {
        format!("{}:{}", self.app_host, self.app_port)
    }
}

fn validate_redis_url(url: &str) -> Result<()> {
    let Some((_, rest)) = url.split_once("://") else {
        bail!("Invalid REDIS_URL format");
    };
    let Some((auth, host)) = rest.split_once('@') else {
        bail!("REDIS_URL must include password authentication");
    };
    if !auth.contains(':') || auth.ends_with(':') || host.is_empty() {
        bail!("REDIS_URL must include valid password authentication");
    }
    Ok(())
}

fn parse_app_modes(raw: &str) -> Result<Vec<AppMode>> {
    let mut has_public = false;
    let mut has_internal = false;
    let mut has_server = false;

    for token in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        match token {
            "all" => {
                has_public = true;
                has_internal = true;
                has_server = true;
            }
            "public" => has_public = true,
            "internal" => has_internal = true,
            "server" => has_server = true,
            other => {
                bail!("Invalid APP_MODES entry: {other}. Expected public, internal, server, or all")
            }
        }
    }

    let mut modes = Vec::with_capacity(3);
    if has_public {
        modes.push(AppMode::Public);
    }
    if has_internal {
        modes.push(AppMode::Internal);
    }
    if has_server {
        modes.push(AppMode::Server);
    }

    if modes.is_empty() {
        bail!("APP_MODES must contain at least one mode");
    }

    Ok(modes)
}

fn load_env_files() {
    let target_env = resolve_target_env();
    let _ = dotenvy::from_filename(".env.local");
    let _ = dotenvy::from_filename(format!(".env.{target_env}"));
    let _ = dotenvy::dotenv();
}

fn resolve_target_env() -> String {
    if let Ok(env_val) = std::env::var("APP_ENV") {
        let trimmed = env_val.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }

    for filename in [".env.local", ".env"] {
        if let Ok(iter) = dotenvy::from_filename_iter(filename) {
            for item in iter.flatten() {
                if item.0 == "APP_ENV" {
                    let trimmed = item.1.trim();
                    if !trimmed.is_empty() {
                        return trimmed.to_owned();
                    }
                }
            }
        }
    }

    String::from(env!("APP_DEFAULT_ENV"))
}

fn require_env(key: &str) -> Result<String> {
    let value = std::env::var(key).with_context(|| format!("Missing env var: {key}"))?;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        bail!("Env var {key} must not be empty");
    }
    Ok(trimmed.to_owned())
}

fn parse_optional_env(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|val| val.trim().to_owned())
        .filter(|val| !val.is_empty())
}

fn parse_required<T>(key: &str) -> Result<T>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    let raw = require_env(key)?;
    raw.parse::<T>()
        .map_err(|err| anyhow::anyhow!("Invalid env var {key}: {err}"))
}

fn parse_compile_u64(key: &str, raw: &str) -> Result<u64> {
    raw.parse::<u64>()
        .map_err(|err| anyhow::anyhow!("Invalid compile metadata {key}: {err}"))
}
