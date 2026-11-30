use anyhow::{Context, Result, bail};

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
    pub swagger_enabled: bool,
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
        let swagger_enabled = parse_required::<bool>("SWAGGER_ENABLED")?;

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
        if app_env == prod_env && cors_origins.iter().any(|origin| origin.contains('*')) {
            bail!("CORS_ORIGINS must not contain wildcard '*' in production");
        }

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
            swagger_enabled,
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

fn parse_required<T>(key: &str) -> Result<T>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    let raw = require_env(key)?;
    raw.parse::<T>()
        .map_err(|err| anyhow::anyhow!("Invalid env var {key}: {err}"))
}
