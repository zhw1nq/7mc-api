use std::sync::Arc;
use std::time::Duration;

use moka::future::Cache;
use reqwest::Client;
use sqlx::MySqlPool;

use crate::features::discord::service::DiscordService;
use crate::features::faceit::service::FaceitService;
use crate::features::steam::service::SteamService;
use crate::infra::config::AppConfig;
use crate::infra::redis::RedisStore;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<AppConfig>,
    pub db: MySqlPool,
    pub redis: RedisStore,
    pub http: Client,
    pub steam: SteamService,
    pub discord: DiscordService,
    pub faceit: FaceitService,
    pub l1_cache: Cache<String, Arc<String>>,
}

impl AppState {
    pub fn new(config: AppConfig, db: MySqlPool, redis: RedisStore, http: Client) -> Self {
        let steam = SteamService::new(http.clone(), redis.clone(), config.steam.clone());
        let discord = DiscordService::new(http.clone(), redis.clone(), config.discord.clone());
        let faceit = FaceitService::new(http.clone(), redis.clone(), config.faceit.clone());
        let l1_cache = Cache::builder()
            .max_capacity(10_000)
            .time_to_live(Duration::from_secs(60))
            .build();

        Self {
            config: Arc::new(config),
            db,
            redis,
            http,
            steam,
            discord,
            faceit,
            l1_cache,
        }
    }
}
