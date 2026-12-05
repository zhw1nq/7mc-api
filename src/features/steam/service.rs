use std::sync::Arc;
use std::time::Duration;

use moka::future::Cache;
use reqwest::Client;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::features::steam::client::{SteamApiClient, SteamPlayerSummary, SteamUpstreamError};
use crate::features::steam::dto::{
    BasicSteamData, SteamAvatarData, SteamLookupData, SteamProfileData,
};
use crate::features::steam::steam_id::{compute_steam_identities, resolve_steam_id64};
use crate::infra::cache_config::SteamCacheConfig;
use crate::infra::config::SteamSettings;
use crate::infra::redis::RedisStore;

#[derive(Clone, Copy, Debug)]
pub enum SteamServiceError {
    NotFound,
    NotConfigured,
    CircuitOpen,
    RateLimited,
    UpstreamHttp(u16),
    Transport,
}

impl From<SteamUpstreamError> for SteamServiceError {
    fn from(value: SteamUpstreamError) -> Self {
        match value {
            SteamUpstreamError::NotConfigured => Self::NotConfigured,
            SteamUpstreamError::CircuitOpen => Self::CircuitOpen,
            SteamUpstreamError::ConcurrencyLimitReached => Self::RateLimited,
            SteamUpstreamError::HttpStatus(code) => Self::UpstreamHttp(code),
            SteamUpstreamError::Transport => Self::Transport,
        }
    }
}

#[derive(Clone)]
pub struct SteamService {
    client: SteamApiClient,
    redis: RedisStore,
    cache: SteamCacheConfig,
    coalesce_cache: Cache<String, Arc<String>>,
}

impl SteamService {
    pub fn new(
        http: Client,
        redis: RedisStore,
        settings: SteamSettings,
        cache: SteamCacheConfig,
        l1_max_capacity: u64,
    ) -> Self {
        let ttl_secs = cache.lookup_ttl_secs.min(cache.basic_ttl_secs).max(1);
        let coalesce_cache = Cache::builder()
            .max_capacity(l1_max_capacity.max(1))
            .time_to_live(Duration::from_secs(ttl_secs))
            .build();

        Self {
            client: SteamApiClient::new(http, redis.clone(), settings),
            redis,
            cache,
            coalesce_cache,
        }
    }

    pub async fn resolve_vanity_slug(&self, slug: &str) -> Result<String, SteamServiceError> {
        let trimmed = slug.trim();
        if !is_valid_vanity_slug(trimmed) {
            return Err(SteamServiceError::NotFound);
        }

        let key = format!("steam:vanity:{}", trimmed.to_ascii_lowercase());
        let ttl = saturating_ttl_i64(self.cache.vanity_ttl_secs);
        let client = self.client.clone();
        let slug_owned = trimmed.to_owned();

        self.cache_wrap(&key, ttl, || async move {
            client
                .resolve_vanity_url(&slug_owned)
                .await
                .map_err(SteamServiceError::from)?
                .ok_or(SteamServiceError::NotFound)
        })
        .await
    }

    pub async fn resolve_to_steam_id64(&self, input: &str) -> Result<String, SteamServiceError> {
        let vanity_error = Arc::new(tokio::sync::Mutex::new(None));
        let vanity_error_ref = vanity_error.clone();

        let resolved = resolve_steam_id64(input, |slug| async move {
            match self.resolve_vanity_slug(&slug).await {
                Ok(id) => Some(id),
                Err(err) => {
                    *vanity_error_ref.lock().await = Some(err);
                    None
                }
            }
        })
        .await;

        if let Some(steam_id) = resolved {
            return Ok(steam_id);
        }

        let maybe_err = vanity_error.lock().await.take();
        Err(maybe_err.unwrap_or(SteamServiceError::NotFound))
    }

    pub async fn get_basic_steam(&self, input: &str) -> Result<BasicSteamData, SteamServiceError> {
        let trimmed = input.trim();
        let neg_key = format!("steam:basic:neg:{}", trimmed.to_ascii_lowercase());
        if self.redis.get_raw(&neg_key).await.is_some() {
            return Err(SteamServiceError::NotFound);
        }

        let steam_id = match self.resolve_to_steam_id64(trimmed).await {
            Ok(id) => id,
            Err(SteamServiceError::NotFound) => {
                self.redis.set_json(&neg_key, &true, 30).await;
                return Err(SteamServiceError::NotFound);
            }
            Err(err) => return Err(err),
        };
        let lookup_key = format!("steam:lookup:{steam_id}");

        if let Some(lookup) = self.read_cached_only::<SteamLookupData>(&lookup_key).await {
            return Ok(BasicSteamData {
                steam_id64: lookup.identities.steam_id64,
                display_name: lookup.profile.display_name,
                avatar_url: lookup.avatar.url,
                vanity_url: lookup.identities.vanity_url,
                profile_url: lookup.profile.profile_url,
            });
        }

        let basic_key = format!("steam:basic:{steam_id}");
        let ttl = saturating_ttl_i64(self.cache.basic_ttl_secs);
        let client = self.client.clone();
        let community_url = self.client.settings().community_base_url;
        let steam_id_owned = steam_id.clone();

        let result = self
            .cache_wrap(&basic_key, ttl, || async move {
                let player = client
                    .get_player_summary(&steam_id_owned)
                    .await
                    .map_err(SteamServiceError::from)?
                    .ok_or(SteamServiceError::NotFound)?;

                let identities = compute_steam_identities(
                    &player.steam_id,
                    Some(&player.profile_url),
                    community_url,
                );

                Ok(BasicSteamData {
                    steam_id64: identities.steam_id64,
                    display_name: player.persona_name,
                    avatar_url: player.avatar_full_url,
                    vanity_url: identities.vanity_url,
                    profile_url: identities.profile_url,
                })
            })
            .await;

        if matches!(result, Err(SteamServiceError::NotFound)) {
            self.redis.set_json(&neg_key, &true, 30).await;
        }
        result
    }

    pub async fn get_lookup_data(
        &self,
        input: &str,
        proxy_prefix: &str,
    ) -> Result<SteamLookupData, SteamServiceError> {
        let steam_id = self.resolve_to_steam_id64(input).await?;
        let cache_key = format!("steam:lookup:{steam_id}");
        let ttl = saturating_ttl_i64(self.cache.lookup_ttl_secs);
        let client = self.client.clone();
        let steam_id_owned = steam_id.clone();

        let mut data = Box::pin(self.cache_wrap(&cache_key, ttl, || async move {
            Box::pin(fetch_and_build_lookup(&client, &steam_id_owned)).await
        }))
        .await?;

        apply_proxy_urls(&mut data.avatar, &data.profile.steam_id64, proxy_prefix);
        Ok(data)
    }

    pub async fn get_avatar_data(
        &self,
        input: &str,
        proxy_prefix: &str,
    ) -> Result<SteamAvatarData, SteamServiceError> {
        let steam_id = self.resolve_to_steam_id64(input).await?;
        let cache_key = format!("steam:avatar:{steam_id}");
        let ttl = saturating_ttl_i64(self.cache.lookup_ttl_secs);
        let client = self.client.clone();
        let steam_id_owned = steam_id.clone();

        let mut avatar = self
            .cache_wrap(&cache_key, ttl, || async move {
                let player = client
                    .get_player_summary(&steam_id_owned)
                    .await
                    .map_err(SteamServiceError::from)?
                    .ok_or(SteamServiceError::NotFound)?;
                Ok(build_avatar_data(
                    &player,
                    "",
                    client.settings().default_avatar_hash,
                ))
            })
            .await?;

        apply_proxy_urls(&mut avatar, &steam_id, proxy_prefix);
        Ok(avatar)
    }

    async fn read_cached_only<T: Serialize + DeserializeOwned>(&self, key: &str) -> Option<T> {
        if let Some(raw) = self.coalesce_cache.get(key).await
            && let Ok(parsed) = sonic_rs::from_str(&raw)
        {
            return Some(parsed);
        }

        let val = self.redis.get_json::<T>(key).await?;
        if let Ok(raw) = sonic_rs::to_string(&val) {
            self.coalesce_cache
                .insert(key.to_owned(), Arc::new(raw))
                .await;
        }
        Some(val)
    }

    async fn cache_wrap<T, F, Fut>(
        &self,
        key: &str,
        ttl_secs: i64,
        compute: F,
    ) -> Result<T, SteamServiceError>
    where
        T: Serialize + DeserializeOwned + Sync,
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<T, SteamServiceError>>,
    {
        let redis = self.redis.clone();
        let key_owned = key.to_owned();

        let raw = self
            .coalesce_cache
            .try_get_with_by_ref(key, async move {
                if let Some(cached_raw) = redis.get_raw(&key_owned).await
                    && sonic_rs::from_str::<T>(&cached_raw).is_ok()
                {
                    return Ok(Arc::new(cached_raw));
                }

                let computed = compute().await?;
                let json =
                    sonic_rs::to_string(&computed).map_err(|_| SteamServiceError::Transport)?;
                redis.set_json(&key_owned, &computed, ttl_secs).await;
                Ok(Arc::new(json))
            })
            .await
            .map_err(|err: Arc<SteamServiceError>| *err)?;

        sonic_rs::from_str(&raw).map_err(|_| SteamServiceError::Transport)
    }
}

async fn fetch_and_build_lookup(
    client: &SteamApiClient,
    steam_id: &str,
) -> Result<SteamLookupData, SteamServiceError> {
    let player = client
        .get_player_summary(steam_id)
        .await
        .map_err(SteamServiceError::from)?
        .ok_or(SteamServiceError::NotFound)?;

    let (bans, friends, level, games, playtime, (xp, xp_needed)) = tokio::join!(
        client.get_player_bans(steam_id),
        client.get_player_friends(steam_id),
        client.get_player_level(steam_id),
        client.get_player_games(steam_id),
        client.get_player_playtime(steam_id),
        client.get_player_badges_and_xp(steam_id),
    );

    let avatar = build_avatar_data(&player, "", client.settings().default_avatar_hash);
    let visibility = parse_visibility(player.community_visibility).to_owned();
    let identities = compute_steam_identities(
        &player.steam_id,
        Some(&player.profile_url),
        client.settings().community_base_url,
    );

    Ok(SteamLookupData {
        profile: SteamProfileData {
            steam_id64: player.steam_id,
            display_name: player.persona_name,
            level,
            xp,
            xp_needed_to_level_up: xp_needed,
            visibility_state: player.community_visibility,
            visibility,
            profile_url: player.profile_url,
        },
        avatar,
        identities,
        details: player.details,
        bans,
        friends: Some(friends),
        games: Some(games),
        playtime: Some(playtime),
    })
}

fn is_valid_vanity_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 64
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

fn build_avatar_data(
    player: &SteamPlayerSummary,
    proxy_prefix: &str,
    default_avatar_hash: &str,
) -> SteamAvatarData {
    let mut avatar = SteamAvatarData {
        url: player.avatar_full_url.clone(),
        medium_url: player.avatar_medium_url.clone(),
        small_url: player.avatar_small_url.clone(),
        proxy_url: String::new(),
        proxy_medium_url: String::new(),
        proxy_small_url: String::new(),
        proxy_json_url: String::new(),
        hash: player.avatar_hash.clone(),
        is_default: player.avatar_hash == default_avatar_hash,
    };
    apply_proxy_urls(&mut avatar, &player.steam_id, proxy_prefix);
    avatar
}

fn apply_proxy_urls(avatar: &mut SteamAvatarData, steam_id: &str, proxy_prefix: &str) {
    let base = proxy_prefix.trim_end_matches('/');
    avatar.proxy_url = format!("{base}/{steam_id}");
    avatar.proxy_medium_url = format!("{base}/{steam_id}?size=medium");
    avatar.proxy_small_url = format!("{base}/{steam_id}?size=small");
    avatar.proxy_json_url = format!("{base}/{steam_id}?format=json");
}

const fn parse_visibility(state: u32) -> &'static str {
    match state {
        1 => "private",
        2 => "friends_only",
        3 => "public",
        _ => "unknown",
    }
}

fn saturating_ttl_i64(secs: u64) -> i64 {
    i64::try_from(secs).unwrap_or(i64::MAX)
}
