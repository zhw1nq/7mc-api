use std::collections::HashMap;
use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use chrono::Utc;
use moka::future::Cache;
use socketioxide::socket::Sid;
use tokio::sync::RwLock;

use crate::features::cs2_bridge::dto::{
    BridgeOfflineEvent, BridgeOverviewInfoEvent, BridgeStartingEvent, CatalogServerItem,
    ServerInfoPayload, ServerScorePayload,
};
use crate::features::servers::service::ServersService;
use crate::infra::redis::RedisStore;
use crate::web::auth::verify_server_key;

const BRIDGE_SESSION_TTL_SECS: i64 = 20;
const BRIDGE_TIMEOUT_MS: i64 = 20_000;
const BRIDGE_ACTIVE_ZSET_KEY: &str = "bridge:v1:servers:active";
const BRIDGE_SERVER_KEY_PREFIX: &str = "bridge:v1:server:";
const BRIDGE_PUB_OVERVIEW: &str = "bridge:pub:overview";
const BRIDGE_PUB_TELEMETRY: &str = "bridge:pub:telemetry";
const BRIDGE_PUB_SCORE_PREFIX: &str = "bridge:pub:score:";

const GUARD_CACHE_CAPACITY: u64 = 20_000;
const AUTH_FAILURE_WINDOW_SECS: u64 = 900;
const AUTH_FAILURE_WINDOW_TTL: i64 = 900;
const AUTH_FAILURE_THRESHOLD_TIER0: u32 = 5;
const AUTH_FAILURE_THRESHOLD_REPEAT: u32 = 3;
const STRICT_MODE_FAILURE_THRESHOLD: u32 = 2;
const BAN_DURATION_TIER1_SECS: u64 = 300;
const BAN_DURATION_TIER1_TTL: i64 = 300;
const BAN_DURATION_TIER2_SECS: u64 = 1_800;
const BAN_DURATION_TIER2_TTL: i64 = 1_800;
const BAN_DURATION_TIER3_SECS: u64 = 86_400;
const BAN_DURATION_TIER3_TTL: i64 = 86_400;
const GLOBAL_FAILURE_WINDOW_SECS: u64 = 60;
const GLOBAL_FAILURE_WINDOW_TTL: i64 = 60;
const GLOBAL_FAILURE_THRESHOLD: u32 = 150;
const STRICT_MODE_TTL_SECS: u64 = 300;
const STRICT_MODE_TTL_I64: i64 = 300;
const PREAUTH_HANDSHAKE_WINDOW_SECS: u64 = 60;
const PREAUTH_HANDSHAKE_LIMIT: u32 = 60;
const MALFORMED_PACKET_WINDOW_SECS: u64 = 60;
const MALFORMED_PACKET_THRESHOLD: u32 = 10;

const BF_BAN_KEY_PREFIX: &str = "cs2bridge:bf:ban:";
const BF_TIER_KEY_PREFIX: &str = "cs2bridge:bf:tier:";
const BF_FAIL_KEY_PREFIX: &str = "cs2bridge:bf:fail:";
const BF_GLOBAL_KEY: &str = "cs2bridge:bf:global";
const BF_STRICT_KEY: &str = "cs2bridge:bf:strict";

#[derive(Clone, Default)]
pub struct Cs2BridgeSecrets {
    pub primary_key: Option<String>,
    pub secondary_key: Option<String>,
    pub accept_token: Option<String>,
}

impl fmt::Debug for Cs2BridgeSecrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cs2BridgeSecrets")
            .field(
                "primary_key",
                &self.primary_key.as_ref().map(|_| "[REDACTED]"),
            )
            .field(
                "secondary_key",
                &self.secondary_key.as_ref().map(|_| "[REDACTED]"),
            )
            .field(
                "accept_token",
                &self.accept_token.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

#[derive(Clone)]
pub struct Cs2BridgeService {
    servers: ServersService,
    redis: RedisStore,
    secrets: Cs2BridgeSecrets,
    auth_dev_skip: bool,
    is_production: bool,
    sessions: Arc<RwLock<HashMap<Sid, String>>>,
    banned_ips: Cache<IpAddr, Instant>,
    ip_tiers: Cache<IpAddr, Arc<AtomicU32>>,
    auth_failures: Cache<IpAddr, Arc<AtomicU32>>,
    global_failures: Arc<RwLock<(Instant, u32)>>,
    strict_until: Arc<RwLock<Option<Instant>>>,
    preauth_handshakes: Cache<IpAddr, Arc<AtomicU32>>,
    malformed_packets: Cache<Sid, Arc<AtomicU32>>,
}

impl Cs2BridgeService {
    pub fn new(
        servers: ServersService,
        redis: RedisStore,
        secrets: Cs2BridgeSecrets,
        auth_dev_skip: bool,
        is_production: bool,
    ) -> Self {
        Self {
            servers,
            redis,
            secrets,
            auth_dev_skip,
            is_production,
            sessions: Arc::new(RwLock::new(HashMap::new())),
            banned_ips: Cache::builder()
                .max_capacity(GUARD_CACHE_CAPACITY)
                .time_to_live(Duration::from_secs(BAN_DURATION_TIER3_SECS))
                .build(),
            ip_tiers: Cache::builder()
                .max_capacity(GUARD_CACHE_CAPACITY)
                .time_to_live(Duration::from_secs(BAN_DURATION_TIER3_SECS))
                .build(),
            auth_failures: Cache::builder()
                .max_capacity(GUARD_CACHE_CAPACITY)
                .time_to_live(Duration::from_secs(AUTH_FAILURE_WINDOW_SECS))
                .build(),
            global_failures: Arc::new(RwLock::new((Instant::now(), 0))),
            strict_until: Arc::new(RwLock::new(None)),
            preauth_handshakes: Cache::builder()
                .max_capacity(GUARD_CACHE_CAPACITY)
                .time_to_live(Duration::from_secs(PREAUTH_HANDSHAKE_WINDOW_SECS))
                .build(),
            malformed_packets: Cache::builder()
                .max_capacity(GUARD_CACHE_CAPACITY)
                .time_to_live(Duration::from_secs(MALFORMED_PACKET_WINDOW_SECS))
                .build(),
        }
    }

    pub async fn is_ip_banned(&self, ip: IpAddr) -> bool {
        if let Some(until) = self.banned_ips.get(&ip).await {
            if Instant::now() < until {
                return true;
            }
            self.banned_ips.invalidate(&ip).await;
        }

        let redis_key = format!("{BF_BAN_KEY_PREFIX}{ip}");
        if let Some(raw) = self.redis.get_raw(&redis_key).await
            && let Ok(secs) = raw.trim().parse::<u64>()
        {
            self.banned_ips
                .insert(ip, Instant::now() + Duration::from_secs(secs.max(1)))
                .await;
            return true;
        }
        false
    }

    pub async fn is_strict_mode(&self) -> bool {
        let now = Instant::now();
        {
            let guard = self.strict_until.read().await;
            if let Some(until) = *guard
                && now < until
            {
                return true;
            }
        }
        if self.redis.get_raw(BF_STRICT_KEY).await.is_some() {
            *self.strict_until.write().await =
                Some(now + Duration::from_secs(STRICT_MODE_TTL_SECS));
            return true;
        }
        false
    }

    pub async fn record_auth_failure(&self, ip: IpAddr) -> u64 {
        let now = Instant::now();
        self.record_global_failure(now).await;
        let strict_active = self.is_strict_mode().await;

        let local_fail_counter = self
            .auth_failures
            .get_with(ip, async { Arc::new(AtomicU32::new(0)) })
            .await;
        let local_fails = local_fail_counter.fetch_add(1, Ordering::Relaxed) + 1;
        let fail_key = format!("{BF_FAIL_KEY_PREFIX}{ip}");
        let redis_fails = self
            .redis
            .incr_with_ttl(&fail_key, AUTH_FAILURE_WINDOW_TTL)
            .await;
        let fails = redis_fails
            .and_then(|v| u32::try_from(v).ok())
            .map_or(local_fails, |r| r.max(local_fails));

        let local_tier_counter = self
            .ip_tiers
            .get_with(ip, async { Arc::new(AtomicU32::new(0)) })
            .await;
        let current_tier = local_tier_counter.load(Ordering::Relaxed);

        let threshold = if strict_active {
            STRICT_MODE_FAILURE_THRESHOLD
        } else if current_tier == 0 {
            AUTH_FAILURE_THRESHOLD_TIER0
        } else {
            AUTH_FAILURE_THRESHOLD_REPEAT
        };

        if fails < threshold {
            return 0;
        }

        self.apply_ip_ban(ip, now, strict_active, fail_key, &local_tier_counter)
            .await
    }

    async fn record_global_failure(&self, now: Instant) {
        let strict_triggered_local = {
            let mut global = self.global_failures.write().await;
            if now.duration_since(global.0).as_secs() >= GLOBAL_FAILURE_WINDOW_SECS {
                global.0 = now;
                global.1 = 1;
            } else {
                global.1 = global.1.saturating_add(1);
            }
            global.1 >= GLOBAL_FAILURE_THRESHOLD
        };

        let global_redis_count = self
            .redis
            .incr_with_ttl(BF_GLOBAL_KEY, GLOBAL_FAILURE_WINDOW_TTL)
            .await;

        if strict_triggered_local
            || global_redis_count.is_some_and(|c| c >= u64::from(GLOBAL_FAILURE_THRESHOLD))
        {
            *self.strict_until.write().await =
                Some(now + Duration::from_secs(STRICT_MODE_TTL_SECS));
            self.redis
                .set_raw(BF_STRICT_KEY, "1", STRICT_MODE_TTL_I64)
                .await;
            tracing::warn!("CS2 bridge strict anti-bruteforce mode activated");
        }
    }

    async fn apply_ip_ban(
        &self,
        ip: IpAddr,
        now: Instant,
        strict_active: bool,
        fail_key: String,
        local_tier_counter: &AtomicU32,
    ) -> u64 {
        let next_local_tier = local_tier_counter.fetch_add(1, Ordering::Relaxed) + 1;
        let tier_key = format!("{BF_TIER_KEY_PREFIX}{ip}");
        let redis_tier = self
            .redis
            .incr_with_ttl(&tier_key, BAN_DURATION_TIER3_TTL)
            .await;
        let tier = redis_tier
            .and_then(|v| u32::try_from(v).ok())
            .map_or(next_local_tier, |r| r.max(next_local_tier));

        let (ban_secs, ban_ttl) = if strict_active && tier == 1 {
            (BAN_DURATION_TIER2_SECS, BAN_DURATION_TIER2_TTL)
        } else {
            match tier {
                1 => (BAN_DURATION_TIER1_SECS, BAN_DURATION_TIER1_TTL),
                2 => (BAN_DURATION_TIER2_SECS, BAN_DURATION_TIER2_TTL),
                _ => (BAN_DURATION_TIER3_SECS, BAN_DURATION_TIER3_TTL),
            }
        };

        self.banned_ips
            .insert(ip, now + Duration::from_secs(ban_secs))
            .await;
        self.auth_failures.invalidate(&ip).await;
        let ban_key = format!("{BF_BAN_KEY_PREFIX}{ip}");
        self.redis
            .set_raw(&ban_key, &ban_secs.to_string(), ban_ttl)
            .await;
        self.redis.del_keys(&[fail_key]).await;

        tracing::warn!(
            peer_ip = %ip,
            tier,
            ban_secs,
            strict_active,
            "Applied CS2 bridge brute-force IP ban"
        );
        ban_secs
    }

    pub async fn allow_preauth_handshake(&self, ip: IpAddr) -> bool {
        let counter = self
            .preauth_handshakes
            .get_with(ip, async { Arc::new(AtomicU32::new(0)) })
            .await;
        let count = counter.fetch_add(1, Ordering::Relaxed) + 1;
        count <= PREAUTH_HANDSHAKE_LIMIT
    }

    pub async fn record_bad_packet(&self, sid: Sid, peer_ip: IpAddr) -> bool {
        let counter = self
            .malformed_packets
            .get_with(sid, async { Arc::new(AtomicU32::new(0)) })
            .await;
        let count = counter.fetch_add(1, Ordering::Relaxed) + 1;
        if count >= MALFORMED_PACKET_THRESHOLD {
            self.malformed_packets.invalidate(&sid).await;
            self.record_auth_failure(peer_ip).await;
            return true;
        }
        false
    }

    pub fn verify_primary_key(&self, provided: Option<&str>) -> bool {
        verify_secret_layer(
            self.secrets.primary_key.as_deref(),
            provided,
            self.auth_dev_skip && !self.is_production,
        )
    }

    pub fn verify_secondary_key(&self, provided: Option<&str>) -> bool {
        verify_secret_layer(
            self.secrets.secondary_key.as_deref(),
            provided,
            self.auth_dev_skip && !self.is_production,
        )
    }

    pub fn verify_accept_token(&self, provided: Option<&str>) -> bool {
        verify_secret_layer(
            self.secrets.accept_token.as_deref(),
            provided,
            self.auth_dev_skip && !self.is_production,
        )
    }

    pub async fn bind_socket(&self, sid: Sid, server_id: String) -> Result<(), &'static str> {
        let mut sessions = self.sessions.write().await;
        if let Some(existing) = sessions.get(&sid)
            && !existing.eq_ignore_ascii_case(&server_id)
        {
            return Err("Socket already bound to a different server");
        }
        sessions.insert(sid, server_id);
        Ok(())
    }

    pub async fn unbind_socket(&self, sid: Sid) -> Option<String> {
        self.malformed_packets.invalidate(&sid).await;
        self.sessions.write().await.remove(&sid)
    }

    pub async fn resolve_target_server_id(
        &self,
        sid: Sid,
        requested_sid: Option<&str>,
    ) -> Option<String> {
        let bound = self.sessions.read().await.get(&sid).cloned()?;
        if let Some(explicit) = requested_sid
            && !bound.eq_ignore_ascii_case(explicit.trim())
        {
            return None;
        }
        Some(bound)
    }

    pub async fn get_all_catalog(&self) -> Result<Vec<CatalogServerItem>, String> {
        let rows = self
            .servers
            .list_catalog_rows()
            .await
            .map_err(|err| format!("Failed to load server catalog: {err:?}"))?;
        Ok(rows
            .into_iter()
            .map(|row| CatalogServerItem {
                id: row.id,
                hostname: row.name,
                address: row.address,
                port: row.port,
                region: row.region,
            })
            .collect())
    }

    pub async fn find_server_by_catalog(
        &self,
        hostname: &str,
        address: &str,
        port: u16,
    ) -> Result<Option<(String, String)>, String> {
        let norm_addr = address.trim();
        let norm_host = hostname.trim().to_lowercase();
        let Some(server) = self
            .servers
            .find_by_address_and_port(norm_addr, port)
            .await
            .map_err(|err| format!("Failed to lookup server catalog: {err:?}"))?
        else {
            return Ok(None);
        };

        if server.name.trim().to_lowercase() != norm_host {
            tracing::warn!(
                address = norm_addr,
                port,
                "CS2 Bridge hostname mismatch during handshake"
            );
            return Ok(None);
        }

        Ok(Some((server.id, server.name)))
    }

    pub async fn set_server_starting(&self, server_id: &str) -> Result<(), String> {
        let now_ms = Utc::now().timestamp_millis();
        let session_key = format!("{BRIDGE_SERVER_KEY_PREFIX}{server_id}:session");
        let event_json = serde_json::to_string(&BridgeStartingEvent {
            event: "server:starting",
            s_id: server_id,
            status: "starting",
        })
        .map_err(|err| format!("Failed to serialize starting event: {err}"))?;

        self.redis
            .write_unprefixed_and_publish(
                &[(&session_key, "starting", BRIDGE_SESSION_TTL_SECS)],
                (BRIDGE_ACTIVE_ZSET_KEY, now_ms, server_id),
                &[
                    (BRIDGE_PUB_OVERVIEW, &event_json),
                    (BRIDGE_PUB_TELEMETRY, &event_json),
                ],
            )
            .await
            .map_err(|_| String::from("Redis unavailable while setting starting state"))?;

        tracing::info!(server_id, "CS2 server state changed to STARTING");
        Ok(())
    }

    pub async fn set_server_info(
        &self,
        server_id: &str,
        payload: &ServerInfoPayload,
    ) -> Result<(), String> {
        let now_ms = Utc::now().timestamp_millis();
        let session_key = format!("{BRIDGE_SERVER_KEY_PREFIX}{server_id}:session");
        let info_key = format!("{BRIDGE_SERVER_KEY_PREFIX}{server_id}:server_info");
        let raw_info_json = serde_json::to_string(&payload.raw)
            .map_err(|err| format!("Failed to serialize server info payload: {err}"))?;
        let overview_json = serde_json::to_string(&BridgeOverviewInfoEvent {
            event: "server:info",
            s_id: server_id,
            status: "online",
            p: payload.p,
            mp: payload.mp,
            m: payload.m.as_deref(),
            pt: payload.pt.as_ref(),
        })
        .map_err(|err| format!("Failed to serialize server overview event: {err}"))?;

        self.redis
            .write_unprefixed_and_publish(
                &[
                    (&session_key, "online", BRIDGE_SESSION_TTL_SECS),
                    (&info_key, &raw_info_json, BRIDGE_SESSION_TTL_SECS),
                ],
                (BRIDGE_ACTIVE_ZSET_KEY, now_ms, server_id),
                &[
                    (BRIDGE_PUB_OVERVIEW, &overview_json),
                    (BRIDGE_PUB_TELEMETRY, &overview_json),
                ],
            )
            .await
            .map_err(|_| String::from("Redis unavailable while updating server info"))?;

        tracing::debug!(
            server_id,
            map = payload.m.as_deref(),
            players = payload.p,
            max_players = payload.mp,
            "CS2 server telemetry info updated"
        );
        Ok(())
    }

    pub async fn set_server_score(
        &self,
        server_id: &str,
        payload: &ServerScorePayload,
    ) -> Result<(), String> {
        let now_ms = Utc::now().timestamp_millis();
        let score_key = format!("{BRIDGE_SERVER_KEY_PREFIX}{server_id}:score");
        let score_channel = format!("{BRIDGE_PUB_SCORE_PREFIX}{server_id}");
        let raw_score_json = serde_json::to_string(&payload.raw)
            .map_err(|err| format!("Failed to serialize server score payload: {err}"))?;

        self.redis
            .write_unprefixed_and_publish(
                &[(&score_key, &raw_score_json, BRIDGE_SESSION_TTL_SECS)],
                (BRIDGE_ACTIVE_ZSET_KEY, now_ms, server_id),
                &[(&score_channel, &raw_score_json)],
            )
            .await
            .map_err(|_| String::from("Redis unavailable while updating server score"))?;

        tracing::debug!(server_id, "CS2 server live score updated");
        Ok(())
    }

    pub async fn reap_expired_servers(&self) -> Result<usize, String> {
        let now_ms = Utc::now().timestamp_millis();
        let cutoff_ms = now_ms - BRIDGE_TIMEOUT_MS;
        let dead_ids = self
            .redis
            .reap_unprefixed_zset_and_keys(
                BRIDGE_ACTIVE_ZSET_KEY,
                cutoff_ms,
                BRIDGE_SERVER_KEY_PREFIX,
                &[":session", ":server_info", ":score"],
            )
            .await
            .map_err(|_| String::from("Redis unavailable while reaping expired CS2 servers"))?;

        if dead_ids.is_empty() {
            return Ok(0);
        }

        let mut serialized_events = Vec::with_capacity(dead_ids.len());
        for s_id in &dead_ids {
            let offline_json = serde_json::to_string(&BridgeOfflineEvent {
                event: "server:offline",
                s_id,
                status: "offline",
                p: 0,
                mp: 0,
                m: "",
                timestamp: now_ms,
            })
            .map_err(|err| format!("Failed to serialize offline event: {err}"))?;
            tracing::warn!(server_id = %s_id, "CS2 server timeout (>20s) marked as OFFLINE");
            serialized_events.push(offline_json);
        }

        let mut publish_pairs = Vec::with_capacity(serialized_events.len() * 2);
        for event_json in &serialized_events {
            publish_pairs.push((BRIDGE_PUB_OVERVIEW, event_json.as_str()));
            publish_pairs.push((BRIDGE_PUB_TELEMETRY, event_json.as_str()));
        }

        if self.redis.publish_batch(&publish_pairs).await.is_err() {
            tracing::warn!("Failed to publish one or more CS2 offline events");
        }
        Ok(dead_ids.len())
    }
}

fn verify_secret_layer(
    expected: Option<&str>,
    provided: Option<&str>,
    allow_dev_skip: bool,
) -> bool {
    let Some(raw) = provided else {
        return allow_dev_skip;
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let Some(expected_key) = expected else {
        return false;
    };
    verify_server_key(trimmed, expected_key)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use crate::features::cs2_bridge::dto::{
        parse_identify_payload, parse_server_info_payload, parse_server_score_payload,
    };
    use crate::infra::cache_config::{
        AuthCacheConfig, CacheSettings, Cs2CacheConfig, DiscordCacheConfig, FaceitCacheConfig,
        L1CacheConfig, LoadoutCacheConfig, PlayerSyncCacheConfig, SteamCacheConfig,
    };
    use crate::infra::config::{
        AppConfig, AppMode, Cs2Settings, DiscordSettings, FaceitSettings, SteamSettings,
        VipcoreSettings,
    };
    use crate::infra::rate_limit_config::RateLimitSettings;

    use super::*;

    fn test_cache_settings() -> CacheSettings {
        CacheSettings {
            l1: L1CacheConfig {
                app_max_capacity: 100,
                app_ttl_secs: 60,
                steam_max_capacity: 10,
                discord_max_capacity: 10,
                faceit_max_capacity: 10,
                cs2_item_max_capacity: 10,
                vipcore_max_capacity: 10,
                player_avatar_max_capacity: 10,
            },
            auth: AuthCacheConfig {
                api_key_ttl_secs: 60,
                admin_access_ttl_secs: 60,
            },
            steam: SteamCacheConfig {
                lookup_ttl_secs: 60,
                vanity_ttl_secs: 60,
                basic_ttl_secs: 60,
            },
            discord: DiscordCacheConfig {
                lookup_ttl_secs: 60,
                collectible_ttl_secs: 60,
                basic_ttl_secs: 60,
                presence_cache_capacity: 10,
            },
            faceit: FaceitCacheConfig {
                lookup_ttl_secs: 60,
                profile_ttl_secs: 60,
                basic_ttl_secs: 60,
            },
            cs2: Cs2CacheConfig {
                item_ttl_secs: 60,
                meta_ttl_secs: 60,
                sync_state_ttl_secs: 60,
            },
            player_sync: PlayerSyncCacheConfig {
                avatar_ttl_secs: 60,
            },
            loadout: LoadoutCacheConfig { ttl_secs: 300 },
        }
    }

    fn test_service(
        secrets: Cs2BridgeSecrets,
        auth_dev_skip: bool,
        is_production: bool,
    ) -> Cs2BridgeService {
        let cfg = test_app_config(&secrets, auth_dev_skip, is_production);
        let pool = sqlx::MySqlPool::connect_lazy("mysql://u:p@127.0.0.1:3306/db").unwrap();
        let redis = RedisStore::build(&cfg).unwrap();
        let modes = crate::features::modes::service::ModesService::new(pool.clone());
        let servers = ServersService::new(pool, modes);
        Cs2BridgeService::new(servers, redis, secrets, auth_dev_skip, is_production)
    }

    fn test_app_config(
        secrets: &Cs2BridgeSecrets,
        auth_dev_skip: bool,
        is_production: bool,
    ) -> AppConfig {
        AppConfig {
            app_env: String::from(if is_production {
                "production"
            } else {
                "development"
            }),
            dev_env: String::from("development"),
            prod_env: String::from("production"),
            app_modes: vec![AppMode::Server],
            app_host: String::from("127.0.0.1"),
            app_port: 3110,
            app_name: String::from("7mc-api"),
            app_version: String::from("0.6.0"),
            app_description: String::from("test"),
            community_name: String::from("7MC"),
            app_url: String::from("http://localhost:3110"),
            powered_by: "zhw1nq",
            development: "vhming.com",
            build: "rust",
            cors_origins: vec![String::from("http://localhost:3000")],
            database_url: String::from("mysql://u:p@127.0.0.1:3306/db"),
            database_max_connections: 2,
            redis_url: String::from("redis://:pass@127.0.0.1:6379/0"),
            redis_key_prefix: String::from("7mc:"),
            redis_pool_size: 1,
            jwt_access_secret: String::from("0123456789abcdef0123456789abcdef"),
            jwt_issuer: String::from("7mc-bridge"),
            auth_dev_skip,
            api_server_key: String::from("server-secret-1234567890"),
            cs2_telemetry_key: secrets.primary_key.clone(),
            cs2_telemetry_secondary_key: secrets.secondary_key.clone(),
            cs2_telemetry_accept_token: secrets.accept_token.clone(),
            rate_limits: RateLimitSettings::from_file("config/rate-limits.toml").unwrap(),
            cache: test_cache_settings(),
            cache_control: crate::infra::cache_control_config::CacheControlSettings::from_file(
                "config/http-headers.toml",
            )
            .unwrap(),
            swagger_enabled: false,
            steam: test_steam_settings(),
            discord: test_discord_settings(),
            faceit: test_faceit_settings(),
            cs2: Cs2Settings {
                api_base_url: String::from("https://example.com"),
                data_dir: String::from("storage/cs2-data"),
                fallback_language: String::from("en"),
                local_concurrency: 1,
                request_timeout_ms: 1000,
                max_retries: 0,
                retry_base_delay_ms: 100,
                circuit_breaker_threshold: 5,
                circuit_breaker_cooldown_ms: 1000,
            },
            vipcore: VipcoreSettings {
                cdn_base_url: String::from("https://example.com"),
                local_concurrency: 1,
                request_timeout_ms: 1000,
                max_retries: 0,
                retry_base_delay_ms: 100,
                circuit_breaker_threshold: 5,
                circuit_breaker_cooldown_ms: 1000,
            },
            logging: crate::infra::config::LoggingSettings {
                to_file: false,
                dir: String::from("storage/logs"),
                http_access: true,
                retention_days: 14,
            },
            domains: crate::infra::config::DomainSettings {
                public: vec![String::from("localhost")],
                internal: vec![String::from("localhost")],
                server: vec![String::from("localhost")],
                websocket: vec![String::from("localhost")],
            },
            player_fallback_avatar_dir: String::from("public"),
        }
    }

    fn test_steam_settings() -> SteamSettings {
        SteamSettings {
            api_key: None,
            api_base_url: "https://api.steampowered.com",
            community_base_url: "https://steamcommunity.com",
            default_avatar_hash: "0",
            local_concurrency: 1,
            global_concurrency: 1,
            semaphore_ttl_secs: 10,
            request_timeout_ms: 1000,
            max_retries: 0,
            retry_base_delay_ms: 100,
            circuit_breaker_threshold: 5,
            circuit_breaker_cooldown_ms: 1000,
        }
    }

    fn test_discord_settings() -> DiscordSettings {
        DiscordSettings {
            selfbot_token: None,
            bot_token: None,
            guild_id: None,
            gateway_enabled: false,
            api_base_url: "https://discord.com/api/v9",
            cdn_base_url: "https://cdn.discordapp.com",
            local_concurrency: 1,
            global_concurrency: 1,
            semaphore_ttl_secs: 10,
            request_timeout_ms: 1000,
            max_retries: 0,
            retry_base_delay_ms: 100,
            circuit_breaker_threshold: 5,
            circuit_breaker_cooldown_ms: 1000,
        }
    }

    fn test_faceit_settings() -> FaceitSettings {
        FaceitSettings {
            api_key: None,
            api_base_url: "https://open.faceit.com/data/v4",
            local_concurrency: 1,
            global_concurrency: 1,
            semaphore_ttl_secs: 10,
            request_timeout_ms: 1000,
            max_retries: 0,
            retry_base_delay_ms: 100,
            circuit_breaker_threshold: 5,
            circuit_breaker_cooldown_ms: 1000,
            recent_matches_limit: 5,
        }
    }

    #[tokio::test]
    async fn three_layer_key_verification_enforces_and_gate_and_dev_skip() {
        let secrets = Cs2BridgeSecrets {
            primary_key: Some(String::from("primary-key-0123456789abcdef")),
            secondary_key: Some(String::from("secondary-key-0123456789abcd")),
            accept_token: Some(String::from("accept-token-0123456789abcdef")),
        };
        let svc = test_service(secrets.clone(), false, true);

        assert!(svc.verify_primary_key(Some("primary-key-0123456789abcdef")));
        assert!(!svc.verify_primary_key(Some("secondary-key-0123456789abcd")));
        assert!(!svc.verify_primary_key(None));

        assert!(svc.verify_secondary_key(Some("secondary-key-0123456789abcd")));
        assert!(!svc.verify_secondary_key(Some("primary-key-0123456789abcdef")));
        assert!(!svc.verify_secondary_key(None));

        assert!(svc.verify_accept_token(Some("accept-token-0123456789abcdef")));
        assert!(!svc.verify_accept_token(Some("wrong-accept-token")));
        assert!(!svc.verify_accept_token(None));

        let dev_svc = test_service(secrets, true, false);
        assert!(dev_svc.verify_primary_key(None));
        assert!(dev_svc.verify_secondary_key(None));
        assert!(dev_svc.verify_accept_token(None));
        assert!(!dev_svc.verify_primary_key(Some("wrong")));
        assert!(!dev_svc.verify_secondary_key(Some("wrong")));
        assert!(!dev_svc.verify_accept_token(Some("wrong")));
    }

    #[test]
    fn identify_payload_accepts_nested_and_stringified_shapes_and_rejects_invalid() {
        let direct = parse_identify_payload(json!({
            "hostname": " 7-Màu Retake #1 ",
            "address": "103.120.45.10",
            "port": "27015",
            "acceptToken": " accept-secret-123 "
        }))
        .unwrap();
        assert_eq!(direct.hostname, "7-Màu Retake #1");
        assert_eq!(direct.address, "103.120.45.10");
        assert_eq!(direct.port, 27015);
        assert_eq!(direct.accept_token.as_deref(), Some("accept-secret-123"));

        let wrapped = parse_identify_payload(json!({
            "data": "{\"hostname\":\"DM\",\"address\":\"dm.7mc.vn\",\"port\":27016}"
        }))
        .unwrap();
        assert_eq!(wrapped.hostname, "DM");
        assert_eq!(wrapped.port, 27016);

        assert!(
            parse_identify_payload(json!({
                "hostname": "bad\nname",
                "address": "1.2.3.4",
                "port": 27015
            }))
            .is_err()
        );
        assert!(
            parse_identify_payload(json!({
                "hostname": "badport",
                "address": "1.2.3.4",
                "port": 0
            }))
            .is_err()
        );
    }

    #[test]
    fn info_and_score_payloads_preserve_passthrough_and_validate_fields() {
        let sid = "550e8400-e29b-41d4-a716-446655440000";
        let info = parse_server_info_payload(json!({
            "sId": sid,
            "m": " de_mirage ",
            "p": "12",
            "mp": 24,
            "pt": [{ "name": "player1", "score": 10 }],
            "custom": "kept"
        }))
        .unwrap();
        assert_eq!(info.s_id.as_deref(), Some(sid));
        assert_eq!(info.m.as_deref(), Some("de_mirage"));
        assert_eq!(info.p, Some(12));
        assert_eq!(info.mp, Some(24));
        assert_eq!(info.raw.get("custom").and_then(Value::as_str), Some("kept"));

        let score = parse_server_score_payload(json!({
            "ct": "7",
            "t": 5,
            "round": 13,
            "phase": "live"
        }))
        .unwrap();
        assert_eq!(score.ct, Some(7));
        assert_eq!(score.t, Some(5));
        assert_eq!(score.round, Some(13));
        assert_eq!(score.raw.get("phase").and_then(Value::as_str), Some("live"));

        assert!(
            parse_server_info_payload(json!({
                "sId": "not-a-uuid",
                "p": 5
            }))
            .is_err()
        );
        assert!(
            parse_server_info_payload(json!({
                "p": -1
            }))
            .is_err()
        );
    }

    #[tokio::test]
    async fn resolve_target_server_id_prevents_unbound_and_cross_server_spoofing() {
        let svc = test_service(Cs2BridgeSecrets::default(), false, false);
        let sid = Sid::new();
        let bound_id = "550e8400-e29b-41d4-a716-446655440000";
        let other_id = "660e8400-e29b-41d4-a716-446655440001";

        assert!(svc.resolve_target_server_id(sid, None).await.is_none());
        assert!(
            svc.resolve_target_server_id(sid, Some(bound_id))
                .await
                .is_none()
        );

        svc.bind_socket(sid, bound_id.to_owned()).await.unwrap();
        assert!(svc.bind_socket(sid, bound_id.to_owned()).await.is_ok());
        assert!(svc.bind_socket(sid, other_id.to_owned()).await.is_err());

        assert_eq!(
            svc.resolve_target_server_id(sid, None).await.as_deref(),
            Some(bound_id)
        );
        assert_eq!(
            svc.resolve_target_server_id(sid, Some(bound_id))
                .await
                .as_deref(),
            Some(bound_id)
        );
        assert!(
            svc.resolve_target_server_id(sid, Some(other_id))
                .await
                .is_none()
        );

        assert_eq!(svc.unbind_socket(sid).await.as_deref(), Some(bound_id));
        assert!(svc.resolve_target_server_id(sid, None).await.is_none());
    }

    #[test]
    fn nested_json_validation_rejects_control_chars_and_deep_nesting() {
        assert!(
            parse_server_info_payload(json!({
                "pt": [{ "name": "bad\nplayer" }]
            }))
            .is_err()
        );
        assert!(
            parse_server_score_payload(json!({
                "a": {"b": {"c": {"d": {"e": {"f": {"g": {"h": {"i": {"j": 1}}}}}}}}}
            }))
            .is_err()
        );
    }

    #[tokio::test]
    async fn brute_force_exponential_backoff_and_strict_mode_protect_bridge() {
        let svc = test_service(Cs2BridgeSecrets::default(), false, true);
        let attacker: IpAddr = "203.0.113.99".parse().unwrap();

        assert!(!svc.is_ip_banned(attacker).await);
        for _ in 0..(AUTH_FAILURE_THRESHOLD_TIER0 - 1) {
            assert_eq!(svc.record_auth_failure(attacker).await, 0);
            assert!(!svc.is_ip_banned(attacker).await);
        }
        assert_eq!(
            svc.record_auth_failure(attacker).await,
            BAN_DURATION_TIER1_SECS
        );
        assert!(svc.is_ip_banned(attacker).await);

        for _ in 0..(AUTH_FAILURE_THRESHOLD_REPEAT - 1) {
            assert_eq!(svc.record_auth_failure(attacker).await, 0);
        }
        assert_eq!(
            svc.record_auth_failure(attacker).await,
            BAN_DURATION_TIER2_SECS
        );

        for _ in 0..(AUTH_FAILURE_THRESHOLD_REPEAT - 1) {
            assert_eq!(svc.record_auth_failure(attacker).await, 0);
        }
        assert_eq!(
            svc.record_auth_failure(attacker).await,
            BAN_DURATION_TIER3_SECS
        );

        let nat_ip: IpAddr = "198.51.100.10".parse().unwrap();
        for _ in 0..PREAUTH_HANDSHAKE_LIMIT {
            assert!(svc.allow_preauth_handshake(nat_ip).await);
        }
        assert!(!svc.allow_preauth_handshake(nat_ip).await);

        let bad_sid = Sid::new();
        let abuser_ip: IpAddr = "192.0.2.50".parse().unwrap();
        for _ in 0..(MALFORMED_PACKET_THRESHOLD - 1) {
            assert!(!svc.record_bad_packet(bad_sid, abuser_ip).await);
        }
        assert!(svc.record_bad_packet(bad_sid, abuser_ip).await);
    }
}
