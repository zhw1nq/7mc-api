use anyhow::{Context, Result, bail};

use crate::infra::cache_config::CacheSettings;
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
    pub local_concurrency: usize,
    pub global_concurrency: u64,
    pub semaphore_ttl_secs: i64,
    pub request_timeout_ms: u64,
    pub max_retries: u32,
    pub retry_base_delay_ms: u64,
    pub circuit_breaker_threshold: u32,
    pub circuit_breaker_cooldown_ms: u64,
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
        })
    }
}

#[derive(Clone, Debug)]
pub struct FaceitSettings {
    pub api_key: Option<String>,
    pub api_base_url: &'static str,
    pub local_concurrency: usize,
    pub global_concurrency: u64,
    pub semaphore_ttl_secs: i64,
    pub request_timeout_ms: u64,
    pub max_retries: u32,
    pub retry_base_delay_ms: u64,
    pub circuit_breaker_threshold: u32,
    pub circuit_breaker_cooldown_ms: u64,
    pub recent_matches_limit: usize,
}

impl FaceitSettings {
    fn from_build_env(api_key: Option<String>) -> Result<Self> {
        Ok(Self {
            api_key,
            api_base_url: env!("FACEIT_API_BASE_URL"),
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
        })
    }
}

#[derive(Clone, Debug)]
pub struct Cs2Settings {
    pub api_base_url: String,
    pub data_dir: String,
    pub fallback_language: String,
    pub local_concurrency: usize,
    pub request_timeout_ms: u64,
    pub max_retries: u32,
    pub retry_base_delay_ms: u64,
    pub circuit_breaker_threshold: u32,
    pub circuit_breaker_cooldown_ms: u64,
}

impl Cs2Settings {
    fn from_env(api_base_url: String, data_dir: String, fallback_language: String) -> Result<Self> {
        Ok(Self {
            api_base_url,
            data_dir,
            fallback_language,
            local_concurrency: usize::try_from(parse_compile_u64(
                "CS2_LOCAL_CONCURRENCY",
                env!("CS2_LOCAL_CONCURRENCY"),
            )?)?,
            request_timeout_ms: parse_compile_u64(
                "CS2_REQUEST_TIMEOUT_MS",
                env!("CS2_REQUEST_TIMEOUT_MS"),
            )?,
            max_retries: u32::try_from(parse_compile_u64(
                "CS2_MAX_RETRIES",
                env!("CS2_MAX_RETRIES"),
            )?)?,
            retry_base_delay_ms: parse_compile_u64(
                "CS2_RETRY_BASE_DELAY_MS",
                env!("CS2_RETRY_BASE_DELAY_MS"),
            )?,
            circuit_breaker_threshold: u32::try_from(parse_compile_u64(
                "CS2_CIRCUIT_BREAKER_THRESHOLD",
                env!("CS2_CIRCUIT_BREAKER_THRESHOLD"),
            )?)?,
            circuit_breaker_cooldown_ms: parse_compile_u64(
                "CS2_CIRCUIT_BREAKER_COOLDOWN_MS",
                env!("CS2_CIRCUIT_BREAKER_COOLDOWN_MS"),
            )?,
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
    pub cache: CacheSettings,
    pub cache_control: CacheControlSettings,
    pub swagger_enabled: bool,
    pub steam: SteamSettings,
    pub discord: DiscordSettings,
    pub faceit: FaceitSettings,
    pub cs2: Cs2Settings,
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
        let cache_store_config_path = require_env("CACHE_STORE_CONFIG_PATH")?;
        let cache = CacheSettings::from_file(&cache_store_config_path)?;
        let http_headers_config_path = require_env("HTTP_HEADERS_CONFIG_PATH")?;
        let cache_control = CacheControlSettings::from_file(&http_headers_config_path)?;
        let swagger_enabled = parse_required::<bool>("SWAGGER_ENABLED")?;
        let steam_api_key = parse_optional_env("STEAM_API_KEY");
        let faceit_api_key = parse_optional_env("FACEIT_API_KEY");
        let discord_selfbot_token = parse_optional_env("DISCORD_SELFBOT_TOKEN");
        let discord_bot_token = parse_optional_env("DISCORD_BOT_TOKEN");
        let discord_guild_id = parse_optional_env("DISCORD_GUILD_ID");
        let discord_gateway_enabled = parse_required::<bool>("DISCORD_GATEWAY_ENABLED")?;
        let cs2_api_base_url = require_env("CS2_API_BASE_URL")?;
        let cs2_data_dir = require_env("CS2_DATA_DIR")?;
        let cs2_fallback_language = require_env("CS2_FALLBACK_LANGUAGE")?;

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
        if app_env == prod_env && !cs2_api_base_url.starts_with("https://") {
            bail!("CS2_API_BASE_URL must use https:// in production");
        }

        let steam = SteamSettings::from_build_env(steam_api_key)?;
        let discord = DiscordSettings::from_build_env(
            discord_selfbot_token,
            discord_bot_token,
            discord_guild_id,
            discord_gateway_enabled,
        )?;
        let faceit = FaceitSettings::from_build_env(faceit_api_key)?;
        let cs2 = Cs2Settings::from_env(cs2_api_base_url, cs2_data_dir, cs2_fallback_language)?;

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
            cache,
            cache_control,
            swagger_enabled,
            steam,
            discord,
            faceit,
            cs2,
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
