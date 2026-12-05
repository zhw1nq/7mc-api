use std::sync::Arc;
use std::time::Duration;

use moka::future::Cache;
use reqwest::Client;
use sqlx::MySqlPool;

use crate::features::admin_access::service::AdminAccessService;
use crate::features::cs2_bridge::service::{Cs2BridgeSecrets, Cs2BridgeService};
use crate::features::cs2_catalog::service::Cs2CatalogService;
use crate::features::discord::service::DiscordService;
use crate::features::faceit::service::FaceitService;
use crate::features::loadout::service::LoadoutService;
use crate::features::modes::service::ModesService;
use crate::features::player_sync::service::PlayerSyncService;
use crate::features::punishments::service::PunishmentsService;
use crate::features::servers::service::ServersService;
use crate::features::steam::service::SteamService;
use crate::features::vipcore::service::VipcoreService;
use crate::infra::config::AppConfig;
use crate::infra::redis::RedisStore;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<AppConfig>,
    pub db: MySqlPool,
    pub redis: RedisStore,
    pub http: Client,
    pub proxy_http: Client,
    pub steam: SteamService,
    pub discord: DiscordService,
    pub faceit: FaceitService,
    pub cs2_catalog: Cs2CatalogService,
    pub vipcore: VipcoreService,
    pub punishments: PunishmentsService,
    pub modes: ModesService,
    pub servers: ServersService,
    pub admin_access: AdminAccessService,
    pub cs2_bridge: Cs2BridgeService,
    pub player_sync: PlayerSyncService,
    pub loadout: LoadoutService,
    pub l1_cache: Cache<String, Arc<String>>,
}

impl AppState {
    pub fn new(
        config: AppConfig,
        db: MySqlPool,
        redis: RedisStore,
        http: Client,
        proxy_http: Client,
    ) -> Self {
        let steam = SteamService::new(
            http.clone(),
            redis.clone(),
            config.steam.clone(),
            config.cache.steam,
            config.cache.l1.steam_max_capacity,
        );
        let discord = DiscordService::new(
            http.clone(),
            redis.clone(),
            config.discord.clone(),
            config.cache.discord,
            config.cache.l1.discord_max_capacity,
        );
        let faceit = FaceitService::new(
            http.clone(),
            redis.clone(),
            config.faceit.clone(),
            config.cache.faceit,
            config.cache.l1.faceit_max_capacity,
        );
        let cs2_catalog = Cs2CatalogService::new(
            http.clone(),
            redis.clone(),
            config.cs2.clone(),
            config.cache.cs2,
            config.cache.l1.cs2_item_max_capacity,
            config.cache.l1.app_ttl_secs,
        );
        let vipcore = VipcoreService::new(
            http.clone(),
            db.clone(),
            redis.clone(),
            config.vipcore.clone(),
            config.cache.l1.vipcore_max_capacity,
        );
        let punishments = PunishmentsService::new(db.clone());
        let modes = ModesService::new(db.clone());
        let servers = ServersService::new(db.clone(), modes.clone());
        let l1_cache = Cache::builder()
            .max_capacity(config.cache.l1.app_max_capacity.max(1))
            .time_to_live(Duration::from_secs(config.cache.l1.app_ttl_secs.max(1)))
            .build();
        let admin_access = AdminAccessService::new(db.clone(), redis.clone(), l1_cache.clone());
        let cs2_bridge = Cs2BridgeService::new(
            servers.clone(),
            redis.clone(),
            Cs2BridgeSecrets {
                primary_key: config.cs2_telemetry_key.clone(),
                secondary_key: config.cs2_telemetry_secondary_key.clone(),
                accept_token: config.cs2_telemetry_accept_token.clone(),
            },
            config.auth_dev_skip,
            config.is_production(),
        );
        let player_sync = PlayerSyncService::new(
            db.clone(),
            discord.clone(),
            redis.clone(),
            http.clone(),
            std::path::Path::new(&config.player_fallback_avatar_dir),
            config.cache.player_sync.avatar_ttl_secs,
            config.cache.l1.player_avatar_max_capacity,
        );
        let loadout = LoadoutService::new(
            db.clone(),
            redis.clone(),
            cs2_catalog.clone(),
            config.cache.l1.app_ttl_secs,
            config.cache.loadout.ttl_secs,
        );

        Self {
            config: Arc::new(config),
            db,
            redis,
            http,
            proxy_http,
            steam,
            discord,
            faceit,
            cs2_catalog,
            vipcore,
            punishments,
            modes,
            servers,
            admin_access,
            cs2_bridge,
            player_sync,
            loadout,
            l1_cache,
        }
    }
}
