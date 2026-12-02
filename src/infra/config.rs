use std::fmt;

use anyhow::{Context, Result, bail};

use crate::infra::cache_config::CacheSettings;
use crate::infra::cache_control_config::CacheControlSettings;
use crate::infra::rate_limit_config::RateLimitSettings;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AppMode {
    Public,
    Internal,
    Server,
    Websocket,
}

impl AppMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Internal => "internal",
            Self::Server => "server",
            Self::Websocket => "websocket",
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
pub struct VipcoreSettings {
    pub cdn_base_url: String,
    pub local_concurrency: usize,
    pub request_timeout_ms: u64,
    pub max_retries: u32,
    pub retry_base_delay_ms: u64,
    pub circuit_breaker_threshold: u32,
    pub circuit_breaker_cooldown_ms: u64,
}

impl VipcoreSettings {
    fn from_env(cdn_base_url: String) -> Result<Self> {
        Ok(Self {
            cdn_base_url,
            local_concurrency: usize::try_from(parse_compile_u64(
                "VIPCORE_LOCAL_CONCURRENCY",
                env!("VIPCORE_LOCAL_CONCURRENCY"),
            )?)?,
            request_timeout_ms: parse_compile_u64(
                "VIPCORE_REQUEST_TIMEOUT_MS",
                env!("VIPCORE_REQUEST_TIMEOUT_MS"),
            )?,
            max_retries: u32::try_from(parse_compile_u64(
                "VIPCORE_MAX_RETRIES",
                env!("VIPCORE_MAX_RETRIES"),
            )?)?,
            retry_base_delay_ms: parse_compile_u64(
                "VIPCORE_RETRY_BASE_DELAY_MS",
                env!("VIPCORE_RETRY_BASE_DELAY_MS"),
            )?,
            circuit_breaker_threshold: u32::try_from(parse_compile_u64(
                "VIPCORE_CIRCUIT_BREAKER_THRESHOLD",
                env!("VIPCORE_CIRCUIT_BREAKER_THRESHOLD"),
            )?)?,
            circuit_breaker_cooldown_ms: parse_compile_u64(
                "VIPCORE_CIRCUIT_BREAKER_COOLDOWN_MS",
                env!("VIPCORE_CIRCUIT_BREAKER_COOLDOWN_MS"),
            )?,
        })
    }
}

#[derive(Clone)]
pub struct AppConfig {
    pub app_env: String,
    pub dev_env: String,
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
    pub development: &'static str,
    pub build: &'static str,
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
    pub cs2_telemetry_key: Option<String>,
    pub cs2_telemetry_secondary_key: Option<String>,
    pub cs2_telemetry_accept_token: Option<String>,
    pub rate_limits: RateLimitSettings,
    pub cache: CacheSettings,
    pub cache_control: CacheControlSettings,
    pub swagger_enabled: bool,
    pub steam: SteamSettings,
    pub discord: DiscordSettings,
    pub faceit: FaceitSettings,
    pub cs2: Cs2Settings,
    pub vipcore: VipcoreSettings,
    pub logging: LoggingSettings,
    pub domains: DomainSettings,
    pub player_fallback_avatar_dir: String,
}

#[derive(Clone, Debug)]
pub struct DomainSettings {
    pub public: Vec<String>,
    pub internal: Vec<String>,
    pub server: Vec<String>,
    pub websocket: Vec<String>,
}

impl DomainSettings {
    fn from_env(app_modes: &[AppMode], is_production: bool) -> Result<Self> {
        Ok(Self {
            public: parse_mode_domains(
                "DOMAIN_PUBLIC",
                app_modes.contains(&AppMode::Public),
                is_production,
            )?,
            internal: parse_mode_domains(
                "DOMAIN_INTERNAL",
                app_modes.contains(&AppMode::Internal),
                is_production,
            )?,
            server: parse_mode_domains(
                "DOMAIN_SERVER",
                app_modes.contains(&AppMode::Server),
                is_production,
            )?,
            websocket: parse_mode_domains(
                "DOMAIN_WS",
                app_modes.contains(&AppMode::Websocket),
                is_production,
            )?,
        })
    }

    pub fn contains_api_domain(&self, host: &str) -> bool {
        self.public.iter().any(|d| d == host)
            || self.internal.iter().any(|d| d == host)
            || self.server.iter().any(|d| d == host)
    }
}

#[derive(Clone, Debug)]
pub struct LoggingSettings {
    pub to_file: bool,
    pub dir: String,
    pub http_access: bool,
    pub retention_days: u16,
}

impl LoggingSettings {
    fn from_env() -> Result<Self> {
        let to_file = parse_required::<bool>("LOG_TO_FILE")?;
        let dir = require_env("LOG_DIR")?;
        let http_access = parse_required::<bool>("LOG_HTTP_ACCESS")?;
        let retention_days = parse_required::<u16>("LOG_RETENTION_DAYS")?;
        if retention_days == 0 {
            bail!("LOG_RETENTION_DAYS must be at least 1");
        }
        Ok(Self {
            to_file,
            dir,
            http_access,
            retention_days,
        })
    }
}

fn load_cs2_bridge_keys() -> (Option<String>, Option<String>, Option<String>) {
    (
        parse_optional_env("CS2_TELEMETRY_KEY"),
        parse_optional_env("CS2_TELEMETRY_SECONDARY_KEY"),
        parse_optional_env("CS2_TELEMETRY_ACCEPT_TOKEN"),
    )
}

#[allow(clippy::too_many_arguments)]
fn validate_runtime_env(
    app_env: &str,
    dev_env: &str,
    prod_env: &str,
    auth_dev_skip: bool,
    cs2_fallback_language: &str,
    app_url: &str,
    cors_origins: &[String],
    database_url: &str,
    redis_url: &str,
    jwt_access_secret: &str,
    api_server_key: &str,
    server_mode_enabled: bool,
    cs2_telemetry_key: Option<&str>,
    cs2_telemetry_secondary_key: Option<&str>,
    cs2_telemetry_accept_token: Option<&str>,
    cs2_api_base_url: &str,
    vipcore_cdn_base_url: &str,
) -> Result<()> {
    if app_env != dev_env && auth_dev_skip {
        bail!("AUTH_DEV_SKIP may only be enabled in {dev_env}");
    }
    if !is_valid_language_token(cs2_fallback_language) {
        bail!("Invalid CS2_FALLBACK_LANGUAGE format");
    }
    if app_env == prod_env {
        validate_production_config(
            app_url,
            cors_origins,
            database_url,
            redis_url,
            jwt_access_secret,
            api_server_key,
            server_mode_enabled,
            cs2_telemetry_key,
            cs2_telemetry_secondary_key,
            cs2_telemetry_accept_token,
            cs2_api_base_url,
            vipcore_cdn_base_url,
        )?;
    }
    Ok(())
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
        let cors_origins = parse_cors_origins(&require_env("CORS_ORIGINS")?)?;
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
        let (cs2_telemetry_key, cs2_telemetry_secondary_key, cs2_telemetry_accept_token) =
            load_cs2_bridge_keys();
        let rate_limits = RateLimitSettings::from_file(&require_env("RATE_LIMIT_CONFIG_PATH")?)?;
        let cache = CacheSettings::from_file(&require_env("CACHE_STORE_CONFIG_PATH")?)?;
        let cache_control =
            CacheControlSettings::from_file(&require_env("HTTP_HEADERS_CONFIG_PATH")?)?;
        let swagger_enabled = parse_required::<bool>("SWAGGER_ENABLED")?;
        let cs2_api_base_url = require_env("CS2_API_BASE_URL")?;
        let cs2_data_dir = require_env("CS2_DATA_DIR")?;
        let cs2_fallback_language = require_env("CS2_FALLBACK_LANGUAGE")?;
        let vipcore_cdn_base_url = require_env("VIPCORE_CDN_BASE_URL")?;

        let dev_env = String::from(env!("APP_DEV_ENV"));
        let prod_env = String::from(env!("APP_PROD_ENV"));
        validate_runtime_env(
            &app_env,
            &dev_env,
            &prod_env,
            auth_dev_skip,
            &cs2_fallback_language,
            &app_url,
            &cors_origins,
            &database_url,
            &redis_url,
            &jwt_access_secret,
            &api_server_key,
            app_modes.contains(&AppMode::Websocket),
            cs2_telemetry_key.as_deref(),
            cs2_telemetry_secondary_key.as_deref(),
            cs2_telemetry_accept_token.as_deref(),
            &cs2_api_base_url,
            &vipcore_cdn_base_url,
        )?;

        Ok(Self {
            domains: DomainSettings::from_env(&app_modes, app_env == prod_env)?,
            app_env,
            dev_env,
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
            development: env!("APP_DEVELOPMENT"),
            build: env!("APP_BUILD"),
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
            cs2_telemetry_key,
            cs2_telemetry_secondary_key,
            cs2_telemetry_accept_token,
            rate_limits,
            cache,
            cache_control,
            swagger_enabled,
            steam: SteamSettings::from_build_env(parse_optional_env("STEAM_API_KEY"))?,
            discord: DiscordSettings::from_build_env(
                parse_optional_env("DISCORD_SELFBOT_TOKEN"),
                parse_optional_env("DISCORD_BOT_TOKEN"),
                parse_optional_env("DISCORD_GUILD_ID"),
                parse_required::<bool>("DISCORD_GATEWAY_ENABLED")?,
            )?,
            faceit: FaceitSettings::from_build_env(parse_optional_env("FACEIT_API_KEY"))?,
            cs2: Cs2Settings::from_env(cs2_api_base_url, cs2_data_dir, cs2_fallback_language)?,
            vipcore: VipcoreSettings::from_env(vipcore_cdn_base_url)?,
            logging: LoggingSettings::from_env()?,
            player_fallback_avatar_dir: require_env("PLAYER_FALLBACK_AVATAR_DIR")?,
        })
    }

    pub fn is_production(&self) -> bool {
        self.app_env == self.prod_env
    }

    pub fn is_development(&self) -> bool {
        self.app_env == self.dev_env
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

    pub fn is_websocket(&self) -> bool {
        self.app_modes.contains(&AppMode::Websocket)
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

impl fmt::Debug for AppConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppConfig")
            .field("app_env", &self.app_env)
            .field("app_modes", &self.app_modes)
            .field("app_host", &self.app_host)
            .field("app_port", &self.app_port)
            .field("app_name", &self.app_name)
            .field("app_version", &self.app_version)
            .field("app_url", &self.app_url)
            .field("cors_origins", &self.cors_origins)
            .field("database_url", &"[REDACTED]")
            .field("redis_url", &"[REDACTED]")
            .field("jwt_access_secret", &"[REDACTED]")
            .field("api_server_key", &"[REDACTED]")
            .field(
                "cs2_telemetry_key",
                &self.cs2_telemetry_key.as_ref().map(|_| "[REDACTED]"),
            )
            .field(
                "cs2_telemetry_secondary_key",
                &self
                    .cs2_telemetry_secondary_key
                    .as_ref()
                    .map(|_| "[REDACTED]"),
            )
            .field(
                "cs2_telemetry_accept_token",
                &self
                    .cs2_telemetry_accept_token
                    .as_ref()
                    .map(|_| "[REDACTED]"),
            )
            .field("auth_dev_skip", &self.auth_dev_skip)
            .field("swagger_enabled", &self.swagger_enabled)
            .field("logging", &self.logging)
            .field("domains", &self.domains)
            .finish_non_exhaustive()
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_production_config(
    app_url: &str,
    cors_origins: &[String],
    database_url: &str,
    redis_url: &str,
    jwt_access_secret: &str,
    api_server_key: &str,
    is_server_mode: bool,
    cs2_telemetry_key: Option<&str>,
    cs2_telemetry_secondary_key: Option<&str>,
    cs2_telemetry_accept_token: Option<&str>,
    cs2_api_base_url: &str,
    vipcore_cdn_base_url: &str,
) -> Result<()> {
    if contains_placeholder(jwt_access_secret) || jwt_access_secret.len() < 32 {
        bail!("JWT_ACCESS_SECRET must be at least 32 non-placeholder characters in production");
    }
    if contains_placeholder(api_server_key) || api_server_key.len() < 16 {
        bail!("API_SERVER_KEY must be at least 16 non-placeholder characters in production");
    }
    validate_bridge_secret("CS2_TELEMETRY_KEY", cs2_telemetry_key, is_server_mode)?;
    validate_bridge_secret(
        "CS2_TELEMETRY_SECONDARY_KEY",
        cs2_telemetry_secondary_key,
        is_server_mode,
    )?;
    validate_bridge_secret(
        "CS2_TELEMETRY_ACCEPT_TOKEN",
        cs2_telemetry_accept_token,
        is_server_mode,
    )?;
    if contains_placeholder(database_url) {
        bail!("DATABASE_URL must not use placeholder values in production");
    }
    if contains_placeholder(redis_url) {
        bail!("REDIS_URL must not use placeholder values in production");
    }
    if contains_placeholder(app_url) || !app_url.starts_with("https://") {
        bail!("APP_URL must use https:// without placeholder values in production");
    }
    if cors_origins
        .iter()
        .any(|origin| origin.contains('*') || contains_placeholder(origin))
    {
        bail!("CORS_ORIGINS must not contain wildcards or placeholder values in production");
    }
    if !cs2_api_base_url.starts_with("https://") {
        bail!("CS2_API_BASE_URL must use https:// in production");
    }
    if !vipcore_cdn_base_url.starts_with("https://") {
        bail!("VIPCORE_CDN_BASE_URL must use https:// in production");
    }
    Ok(())
}

fn validate_bridge_secret(name: &str, value: Option<&str>, required: bool) -> Result<()> {
    match value {
        Some(secret) => {
            if contains_placeholder(secret) || secret.len() < 24 {
                bail!("{name} must be at least 24 non-placeholder characters in production");
            }
            Ok(())
        }
        None if required => {
            bail!("{name} is required in production when websocket mode is enabled")
        }
        None => Ok(()),
    }
}

pub fn normalize_domain_host(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty()
        || trimmed.contains("://")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('*')
        || trimmed.contains('@')
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return None;
    }

    let host_only = if let Some(rest) = trimmed.strip_prefix('[') {
        let (inside, after) = rest.split_once(']')?;
        if !after.is_empty() && !after.starts_with(':') {
            return None;
        }
        inside
    } else {
        match trimmed.split_once(':') {
            Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
                host
            }
            Some(_) => return None,
            None => trimmed.as_str(),
        }
    };

    let clean = host_only.trim_end_matches('.');
    if clean.is_empty() {
        None
    } else {
        Some(clean.to_owned())
    }
}

fn parse_mode_domains(var_name: &str, required: bool, is_production: bool) -> Result<Vec<String>> {
    let Some(raw) = parse_optional_env(var_name) else {
        if required {
            bail!("{var_name} is required when its mode is enabled in APP_MODES");
        }
        return Ok(Vec::new());
    };

    parse_domain_list(var_name, &raw, required, is_production)
}

fn parse_domain_list(
    var_name: &str,
    raw: &str,
    required: bool,
    is_production: bool,
) -> Result<Vec<String>> {
    let mut domains = Vec::new();
    for part in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if contains_placeholder(part) {
            bail!("{var_name} must not use placeholder values");
        }
        let Some(host) = normalize_domain_host(part) else {
            bail!("Invalid domain entry in {var_name}: {part}");
        };
        if is_production
            && (host == "localhost"
                || host.ends_with(".localhost")
                || host.parse::<std::net::IpAddr>().is_ok())
        {
            bail!("{var_name} must not use localhost or raw IP addresses in production: {part}");
        }
        if !domains.contains(&host) {
            domains.push(host);
        }
    }

    if required && domains.is_empty() {
        bail!("{var_name} must contain at least one domain");
    }

    Ok(domains)
}

fn parse_cors_origins(raw: &str) -> Result<Vec<String>> {
    let origins: Vec<String> = raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    if origins.is_empty() {
        bail!("CORS_ORIGINS must contain at least one origin");
    }
    Ok(origins)
}

fn contains_placeholder(value: &str) -> bool {
    value.to_ascii_lowercase().contains("replace_with_")
}

fn is_valid_language_token(code: &str) -> bool {
    (2..=16).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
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
    let mut has_websocket = false;

    for token in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        match token {
            "all" => {
                has_public = true;
                has_internal = true;
                has_server = true;
                has_websocket = true;
            }
            "public" => has_public = true,
            "internal" => has_internal = true,
            "server" => has_server = true,
            "websocket" | "ws" => has_websocket = true,
            other => {
                bail!(
                    "Invalid APP_MODES entry: {other}. Expected public, internal, server, websocket, or all"
                )
            }
        }
    }

    let mut modes = Vec::with_capacity(4);
    if has_public {
        modes.push(AppMode::Public);
    }
    if has_internal {
        modes.push(AppMode::Internal);
    }
    if has_server {
        modes.push(AppMode::Server);
    }
    if has_websocket {
        modes.push(AppMode::Websocket);
    }

    if modes.is_empty() {
        bail!("APP_MODES must contain at least one mode");
    }

    Ok(modes)
}

fn load_env_files() {
    if let Ok(explicit) = std::env::var("ENV_FILE") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            let _ = dotenvy::from_path(trimmed);
            return;
        }
    }

    let target_env = resolve_target_env();
    if target_env != env!("APP_PROD_ENV") {
        let _ = dotenvy::from_filename(".env.local");
    }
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

    for filename in [".env", ".env.local"] {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_app_modes_supports_websocket_and_all() {
        let modes = parse_app_modes("public,internal,server,websocket").unwrap();
        assert_eq!(
            modes,
            vec![
                AppMode::Public,
                AppMode::Internal,
                AppMode::Server,
                AppMode::Websocket,
            ]
        );
        assert_eq!(parse_app_modes("ws").unwrap(), vec![AppMode::Websocket]);
        assert_eq!(parse_app_modes("all").unwrap().len(), 4);
        assert!(parse_app_modes("unknown").is_err());
    }

    #[test]
    fn parse_domain_list_enforces_production_safety_rules() {
        let dev =
            parse_domain_list("DOMAIN_PUBLIC", "localhost, 127.0.0.1:41828", true, false).unwrap();
        assert_eq!(
            dev,
            vec![String::from("localhost"), String::from("127.0.0.1")]
        );

        let prod = parse_domain_list("DOMAIN_WS", "WS.VHMING.COM", true, true).unwrap();
        assert_eq!(prod, vec![String::from("ws.vhming.com")]);

        assert!(parse_domain_list("DOMAIN_WS", "localhost", true, true).is_err());
        assert!(parse_domain_list("DOMAIN_WS", "127.0.0.1", true, true).is_err());
        assert!(parse_domain_list("DOMAIN_WS", "*.vhming.com", true, true).is_err());
        assert!(parse_domain_list("DOMAIN_WS", "https://ws.vhming.com", true, true).is_err());
    }
}
