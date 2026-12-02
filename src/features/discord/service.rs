use std::sync::Arc;
use std::time::Duration;

use moka::future::Cache;
use reqwest::Client;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::features::discord::client::{
    DiscordApiClient, DiscordUpstreamError, RawDiscordActivity, RawDiscordClientStatus,
    RawDiscordUserProfileResponse,
};
use crate::features::discord::dto::{
    BasicDiscordData, DiscordActivity, DiscordActivityAssets, DiscordActivityEmoji,
    DiscordActivityTimestamps, DiscordAvatarData, DiscordAvatarDecorationAssets,
    DiscordAvatarDecorationData, DiscordBadge, DiscordBannerData, DiscordClanData,
    DiscordClientStatus, DiscordCollectibleItem, DiscordCollectibleProduct,
    DiscordCollectiblesData, DiscordGatewayStatus, DiscordLookupResult, DiscordNameplateAssets,
    DiscordNameplateData, DiscordPremiumData, DiscordPresence, DiscordProfileData,
    DiscordProfileEffectData,
};
use crate::features::discord::gateway::DiscordGateway;
use crate::features::discord::snowflake::{
    format_discord_avatar_url, format_discord_badge_icon_url, format_discord_banner_url,
    format_discord_clan_badge_url, format_discord_decoration_asset_urls,
    format_discord_nameplate_asset_urls, is_safe_asset_segment, resolve_discord_user_id,
};
use crate::infra::cache_config::DiscordCacheConfig;
use crate::infra::config::DiscordSettings;
use crate::infra::redis::RedisStore;

#[derive(Clone, Copy, Debug)]
pub enum DiscordServiceError {
    NotFound,
    NotConfigured,
    CircuitOpen,
    RateLimited,
    UpstreamHttp(u16),
    Transport,
}

impl From<DiscordUpstreamError> for DiscordServiceError {
    fn from(value: DiscordUpstreamError) -> Self {
        match value {
            DiscordUpstreamError::NotConfigured => Self::NotConfigured,
            DiscordUpstreamError::CircuitOpen => Self::CircuitOpen,
            DiscordUpstreamError::ConcurrencyLimitReached => Self::RateLimited,
            DiscordUpstreamError::HttpStatus(code) => Self::UpstreamHttp(code),
            DiscordUpstreamError::Transport => Self::Transport,
        }
    }
}

#[derive(Clone)]
pub struct DiscordService {
    client: DiscordApiClient,
    gateway: DiscordGateway,
    redis: RedisStore,
    cache: DiscordCacheConfig,
    coalesce_cache: Cache<String, Arc<String>>,
}

impl DiscordService {
    pub fn new(
        http: Client,
        redis: RedisStore,
        settings: DiscordSettings,
        cache: DiscordCacheConfig,
        l1_max_capacity: u64,
    ) -> Self {
        let ttl_secs = cache.lookup_ttl_secs.min(cache.basic_ttl_secs).max(1);
        let coalesce_cache = Cache::builder()
            .max_capacity(l1_max_capacity.max(1))
            .time_to_live(Duration::from_secs(ttl_secs))
            .build();

        let gateway = DiscordGateway::new(settings.clone(), cache.presence_cache_capacity);
        let client = DiscordApiClient::new(http, redis.clone(), settings);

        Self {
            client,
            gateway,
            redis,
            cache,
            coalesce_cache,
        }
    }

    pub async fn start_gateway(&self) {
        self.gateway.start().await;
    }

    pub async fn stop_gateway(&self) {
        self.gateway.stop().await;
    }

    pub async fn get_gateway_status(&self) -> DiscordGatewayStatus {
        self.gateway.status().await
    }

    pub async fn get_basic_discord(
        &self,
        input: &str,
    ) -> Result<BasicDiscordData, DiscordServiceError> {
        let user_id = resolve_discord_user_id(input).ok_or(DiscordServiceError::NotFound)?;
        let neg_key = format!("discord:basic:neg:{user_id}");
        if self.redis.get_raw(&neg_key).await.is_some() {
            return Err(DiscordServiceError::NotFound);
        }
        let lookup_key = format!("discord:lookup:{user_id}");

        if let Some(lookup) = self
            .read_cached_only::<DiscordLookupResult>(&lookup_key)
            .await
        {
            let live_status = self
                .gateway
                .get_presence(&user_id)
                .await
                .map_or(lookup.presence.status, |p| p.status);
            return Ok(BasicDiscordData {
                id: lookup.profile.id,
                username: lookup.profile.username,
                global_name: lookup.profile.global_name,
                avatar_url: lookup.avatar.url,
                banner_url: lookup.avatar.banner.url,
                presence_status: live_status,
                profile_url: lookup.profile.profile_url,
            });
        }

        let basic_key = format!("discord:basic:{user_id}");
        let ttl = saturating_ttl_i64(self.cache.basic_ttl_secs);
        let client = self.client.clone();
        let gateway = self.gateway.clone();
        let user_id_owned = user_id.clone();

        let result = self
            .cache_wrap(&basic_key, ttl, || async move {
                let raw = client
                    .fetch_user_profile(&user_id_owned)
                    .await
                    .map_err(DiscordServiceError::from)?
                    .ok_or(DiscordServiceError::NotFound)?;
                let safe_id =
                    if raw.user.id.bytes().all(|b| b.is_ascii_digit()) && !raw.user.id.is_empty() {
                        raw.user.id.clone()
                    } else {
                        user_id_owned
                    };
                let cdn_base = client.settings().cdn_base_url;
                let avatar_url =
                    format_discord_avatar_url(cdn_base, &safe_id, raw.user.avatar.as_deref());
                let banner_url =
                    format_discord_banner_url(cdn_base, &safe_id, raw.user.banner.as_deref());
                let presence = parse_presence(gateway.get_presence(&safe_id).await, &raw);

                Ok(BasicDiscordData {
                    profile_url: format!("https://discord.com/users/{safe_id}"),
                    id: safe_id,
                    username: raw.user.username,
                    global_name: raw.user.global_name,
                    avatar_url,
                    banner_url,
                    presence_status: presence.status,
                })
            })
            .await;

        let mut data = match result {
            Ok(val) => val,
            Err(DiscordServiceError::NotFound) => {
                self.redis.set_json(&neg_key, &true, 30).await;
                return Err(DiscordServiceError::NotFound);
            }
            Err(err) => return Err(err),
        };

        if let Some(live) = self.gateway.get_presence(&user_id).await {
            data.presence_status = live.status;
        }
        Ok(data)
    }

    pub async fn get_lookup_data(
        &self,
        input: &str,
        proxy_prefix: &str,
    ) -> Result<DiscordLookupResult, DiscordServiceError> {
        let user_id = resolve_discord_user_id(input).ok_or(DiscordServiceError::NotFound)?;
        let cache_key = format!("discord:lookup:{user_id}");
        let ttl = saturating_ttl_i64(self.cache.lookup_ttl_secs);
        let service = self.clone();
        let user_id_owned = user_id.clone();

        let mut data = Box::pin(self.cache_wrap(&cache_key, ttl, || async move {
            Box::pin(service.fetch_and_build_lookup(&user_id_owned)).await
        }))
        .await?;

        if let Some(live) = self.gateway.get_presence(&user_id).await {
            data.presence = live;
        }
        apply_proxy_urls(&mut data.avatar, &data.profile.id, proxy_prefix);
        Ok(data)
    }

    pub async fn get_avatar_data(
        &self,
        input: &str,
        proxy_prefix: &str,
    ) -> Result<DiscordAvatarData, DiscordServiceError> {
        let lookup = Box::pin(self.get_lookup_data(input, proxy_prefix)).await?;
        Ok(lookup.avatar)
    }

    async fn get_collectible_product(&self, sku_id: &str) -> Option<DiscordCollectibleProduct> {
        if !is_safe_asset_segment(sku_id) {
            return None;
        }
        let cache_key = format!("discord:collectible:{sku_id}");
        let ttl = saturating_ttl_i64(self.cache.collectible_ttl_secs);
        let client = self.client.clone();
        let sku_owned = sku_id.to_owned();

        self.cache_wrap(&cache_key, ttl, || async move {
            client
                .fetch_collectible_product(&sku_owned)
                .await
                .ok_or(DiscordServiceError::NotFound)
        })
        .await
        .ok()
    }

    async fn fetch_and_build_lookup(
        self,
        user_id: &str,
    ) -> Result<DiscordLookupResult, DiscordServiceError> {
        let mut raw = self
            .client
            .fetch_user_profile(user_id)
            .await
            .map_err(DiscordServiceError::from)?
            .ok_or(DiscordServiceError::NotFound)?;

        if raw.user.id.is_empty() || !raw.user.id.bytes().all(|b| b.is_ascii_digit()) {
            raw.user.id = user_id.to_owned();
        }

        let decoration_sku = raw
            .user
            .avatar_decoration_data
            .as_ref()
            .and_then(|d| d.sku_id.as_deref());
        let nameplate_sku = raw
            .user
            .collectibles
            .as_ref()
            .and_then(|c| c.nameplate.as_ref())
            .map(|n| n.sku_id.as_str());
        let effect_sku = raw
            .user_profile
            .as_ref()
            .and_then(|p| p.profile_effect.as_ref())
            .map(|e| e.sku_id.as_str());

        let (decoration_details, nameplate_details, effect_details) = tokio::join!(
            fetch_optional_collectible(&self, decoration_sku),
            fetch_optional_collectible(&self, nameplate_sku),
            fetch_optional_collectible(&self, effect_sku),
        );

        let cdn_base = self.client.settings().cdn_base_url;
        let bot_presence = self.gateway.get_presence(&raw.user.id).await;

        Ok(DiscordLookupResult {
            presence: parse_presence(bot_presence, &raw),
            profile: parse_profile(&raw),
            avatar: parse_avatar(&raw, cdn_base, decoration_details),
            badges: parse_badges(&raw, cdn_base),
            collectibles: parse_collectibles(&raw, cdn_base, nameplate_details, effect_details),
            clan: parse_clan(&raw, cdn_base),
            premium: parse_premium(&raw),
        })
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
    ) -> Result<T, DiscordServiceError>
    where
        T: Serialize + DeserializeOwned + Sync,
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<T, DiscordServiceError>>,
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
                    sonic_rs::to_string(&computed).map_err(|_| DiscordServiceError::Transport)?;
                redis.set_json(&key_owned, &computed, ttl_secs).await;
                Ok(Arc::new(json))
            })
            .await
            .map_err(|err: Arc<DiscordServiceError>| *err)?;

        sonic_rs::from_str(&raw).map_err(|_| DiscordServiceError::Transport)
    }
}

async fn fetch_optional_collectible(
    service: &DiscordService,
    sku_id: Option<&str>,
) -> Option<DiscordCollectibleProduct> {
    let sku = sku_id?;
    service.get_collectible_product(sku).await
}

fn apply_proxy_urls(avatar: &mut DiscordAvatarData, user_id: &str, proxy_prefix: &str) {
    let base = proxy_prefix.trim_end_matches('/');
    avatar.proxy_url = format!("{base}/{user_id}");
    avatar.banner.proxy_url = avatar
        .banner
        .url
        .as_ref()
        .map(|_| format!("{base}/{user_id}?type=banner"));
}

fn parse_profile(data: &RawDiscordUserProfileResponse) -> DiscordProfileData {
    let user = &data.user;
    let user_profile = data.user_profile.as_ref();

    let bio = user
        .bio
        .as_ref()
        .filter(|v| !v.is_empty())
        .cloned()
        .or_else(|| {
            user_profile
                .and_then(|p| p.bio.as_ref())
                .filter(|v| !v.is_empty())
                .cloned()
        });

    let pronouns = user_profile
        .and_then(|p| p.pronouns.as_ref())
        .filter(|v| !v.is_empty())
        .cloned();

    let accent_color = user
        .accent_color
        .or_else(|| user_profile.and_then(|p| p.accent_color));

    DiscordProfileData {
        id: user.id.clone(),
        username: user.username.clone(),
        global_name: user.global_name.clone(),
        discriminator: user.discriminator.clone(),
        legacy_username: data.legacy_username.clone(),
        bio,
        pronouns,
        accent_color,
        banner_color: user.banner_color.clone(),
        flags: user.flags.unwrap_or(0),
        public_flags: user.public_flags.unwrap_or(0),
        profile_url: format!("https://discord.com/users/{}", user.id),
    }
}

fn parse_avatar(
    data: &RawDiscordUserProfileResponse,
    cdn_base_url: &str,
    decoration_details: Option<DiscordCollectibleProduct>,
) -> DiscordAvatarData {
    let user = &data.user;
    let avatar_url = format_discord_avatar_url(cdn_base_url, &user.id, user.avatar.as_deref());
    let banner_url = format_discord_banner_url(cdn_base_url, &user.id, user.banner.as_deref());

    let decoration = user.avatar_decoration_data.as_ref().map(|dec| {
        let assets = dec.sku_id.as_deref().filter(|s| !s.is_empty()).map(|sku| {
            let (static_url, animated) = format_discord_decoration_asset_urls(cdn_base_url, sku);
            DiscordAvatarDecorationAssets {
                static_url,
                animated,
            }
        });
        DiscordAvatarDecorationData {
            asset: dec.asset.clone(),
            assets,
            sku_id: dec.sku_id.clone(),
            expires_at: dec.expires_at.clone(),
            details: decoration_details,
        }
    });

    DiscordAvatarData {
        banner: DiscordBannerData {
            hash: user.banner.clone(),
            url: banner_url,
            color: user.banner_color.clone(),
            proxy_url: None,
        },
        hash: user.avatar.clone(),
        url: avatar_url,
        proxy_url: String::new(),
        decoration,
    }
}

fn parse_badges(data: &RawDiscordUserProfileResponse, cdn_base_url: &str) -> Vec<DiscordBadge> {
    data.badges
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|badge| DiscordBadge {
            id: badge.id.clone(),
            description: badge.description.clone(),
            icon: badge.icon.clone(),
            icon_url: format_discord_badge_icon_url(cdn_base_url, &badge.icon),
        })
        .collect()
}

fn parse_collectibles(
    data: &RawDiscordUserProfileResponse,
    cdn_base_url: &str,
    nameplate_details: Option<DiscordCollectibleProduct>,
    profile_effect_details: Option<DiscordCollectibleProduct>,
) -> DiscordCollectiblesData {
    let user_profile = data.user_profile.as_ref();

    let nameplate = data
        .user
        .collectibles
        .as_ref()
        .and_then(|c| c.nameplate.as_ref())
        .map(|np| {
            let (static_url, video) = format_discord_nameplate_asset_urls(cdn_base_url, &np.sku_id);
            DiscordNameplateData {
                asset: np.asset.clone(),
                assets: DiscordNameplateAssets { static_url, video },
                palette: np.palette.clone(),
                label: np.label.clone(),
                sku_id: np.sku_id.clone(),
                expires_at: np.expires_at.clone(),
                details: nameplate_details,
            }
        });

    let profile_effect = user_profile
        .and_then(|p| p.profile_effect.as_ref())
        .map(|eff| DiscordProfileEffectData {
            sku_id: eff.sku_id.clone(),
            expires_at: eff.expires_at.clone(),
            details: profile_effect_details,
        });

    let items = user_profile
        .and_then(|p| p.collectibles.as_deref())
        .unwrap_or_default()
        .iter()
        .map(|item| DiscordCollectibleItem {
            sku_id: item.sku_id.clone(),
            kind: item.kind,
            expires_at: item.expires_at.clone(),
        })
        .collect();

    DiscordCollectiblesData {
        nameplate,
        profile_effect,
        items,
    }
}

fn parse_clan(data: &RawDiscordUserProfileResponse, cdn_base_url: &str) -> Option<DiscordClanData> {
    let clan = data
        .user
        .clan
        .as_ref()
        .or(data.user.primary_guild.as_ref())?;
    let badge_url = format_discord_clan_badge_url(
        cdn_base_url,
        Some(clan.identity_guild_id.as_str()),
        Some(clan.badge.as_str()),
    );
    Some(DiscordClanData {
        identity_guild_id: clan.identity_guild_id.clone(),
        identity_enabled: clan.identity_enabled,
        tag: clan.tag.clone(),
        badge: clan.badge.clone(),
        badge_url,
    })
}

fn parse_premium(data: &RawDiscordUserProfileResponse) -> DiscordPremiumData {
    DiscordPremiumData {
        kind: data.premium_type.unwrap_or(0),
        since: data.premium_since.clone(),
        guild_since: data.premium_guild_since.clone(),
    }
}

fn parse_client_status(raw: &RawDiscordClientStatus) -> DiscordClientStatus {
    DiscordClientStatus {
        desktop: raw.desktop.clone(),
        mobile: raw.mobile.clone(),
        web: raw.web.clone(),
        embedded: raw.embedded.clone(),
    }
}

fn parse_raw_activity(act: &RawDiscordActivity) -> DiscordActivity {
    DiscordActivity {
        id: act.id.clone(),
        name: act.name.clone(),
        kind: act.kind,
        state: act.state.clone(),
        details: act.details.clone(),
        created_at: act.created_at,
        timestamps: act.timestamps.as_ref().map(|ts| DiscordActivityTimestamps {
            start: ts.start,
            end: ts.end,
        }),
        assets: act.assets.as_ref().map(|assets| DiscordActivityAssets {
            large_image: assets.large_image.clone(),
            large_text: assets.large_text.clone(),
            small_image: assets.small_image.clone(),
            small_text: assets.small_text.clone(),
        }),
        emoji: act.emoji.as_ref().map(|emoji| DiscordActivityEmoji {
            id: emoji.id.clone(),
            name: emoji.name.clone(),
            animated: emoji.animated,
        }),
    }
}

fn parse_presence(
    bot_presence: Option<DiscordPresence>,
    data: &RawDiscordUserProfileResponse,
) -> DiscordPresence {
    if let Some(presence) = bot_presence {
        return presence;
    }

    let status = data
        .status
        .as_deref()
        .or(data.user_status.as_deref())
        .unwrap_or("offline")
        .to_owned();

    let client_status = data.client_status.as_ref().map(parse_client_status);
    let activities = data
        .activities
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(parse_raw_activity)
        .collect();

    DiscordPresence {
        status,
        client_status,
        activities,
    }
}

fn saturating_ttl_i64(secs: u64) -> i64 {
    i64::try_from(secs).unwrap_or(i64::MAX)
}
