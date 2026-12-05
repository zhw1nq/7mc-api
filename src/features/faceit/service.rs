use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, SecondsFormat};
use moka::future::Cache;
use reqwest::Client;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::task::JoinSet;

use crate::features::faceit::client::{
    FaceitApiClient, FaceitUpstreamError, RawFaceitBansResponse, RawFaceitCs2StatsResponse,
    RawFaceitMatchHistoryResponse, RawFaceitMatchStatsResponse, RawFaceitPlayerRankingResponse,
    RawFaceitPlayerResponse,
};
use crate::features::faceit::dto::{
    BasicFaceitData, FaceitAvatarData, FaceitBanItem, FaceitBansData, FaceitGameData,
    FaceitGameServerPlayerSummary, FaceitInfractions, FaceitInternalLookupResult,
    FaceitLookupResult, FaceitProfileData, FaceitRankingData, FaceitRecentMatch, FaceitStatsData,
};
use crate::features::faceit::identifier::{
    FaceitIdentifierKind, classify_faceit_identifier, format_map_name, normalize_faceit_region,
    percent_encode_segment,
};
use crate::infra::cache_config::FaceitCacheConfig;
use crate::infra::config::FaceitSettings;
use crate::infra::redis::RedisStore;

#[derive(Clone, Copy, Debug)]
pub enum FaceitServiceError {
    NotFound,
    NotConfigured,
    CircuitOpen,
    RateLimited,
    UpstreamHttp(u16),
    Transport,
}

impl From<FaceitUpstreamError> for FaceitServiceError {
    fn from(value: FaceitUpstreamError) -> Self {
        match value {
            FaceitUpstreamError::NotConfigured => Self::NotConfigured,
            FaceitUpstreamError::CircuitOpen => Self::CircuitOpen,
            FaceitUpstreamError::ConcurrencyLimitReached => Self::RateLimited,
            FaceitUpstreamError::HttpStatus(code) => Self::UpstreamHttp(code),
            FaceitUpstreamError::Transport => Self::Transport,
        }
    }
}

#[derive(Clone)]
pub struct FaceitService {
    client: FaceitApiClient,
    redis: RedisStore,
    cache: FaceitCacheConfig,
    coalesce_cache: Cache<String, Arc<String>>,
}

impl FaceitService {
    pub fn new(
        http: Client,
        redis: RedisStore,
        settings: FaceitSettings,
        cache: FaceitCacheConfig,
        l1_max_capacity: u64,
    ) -> Self {
        let ttl_secs = cache
            .lookup_ttl_secs
            .min(cache.profile_ttl_secs)
            .min(cache.basic_ttl_secs)
            .max(1);
        let coalesce_cache = Cache::builder()
            .max_capacity(l1_max_capacity.max(1))
            .time_to_live(Duration::from_secs(ttl_secs))
            .build();

        Self {
            client: FaceitApiClient::new(http, redis.clone(), settings),
            redis,
            cache,
            coalesce_cache,
        }
    }

    pub async fn get_basic_faceit(
        &self,
        identifier: &str,
    ) -> Result<BasicFaceitData, FaceitServiceError> {
        let canonical = canonical_identifier_key(identifier);
        let neg_key = format!("faceit:basic:neg:{canonical}");
        if self.redis.get_raw(&neg_key).await.is_some() {
            return Err(FaceitServiceError::NotFound);
        }
        let lookup_key = format!("faceit:lookup:{canonical}");

        if let Some(lookup) = self
            .read_cached_only::<FaceitLookupResult>(&lookup_key)
            .await
        {
            let banned = lookup.bans.is_banned;
            let challenger = lookup.game.as_ref().is_some_and(|g| g.challenger);
            let level = lookup.game.and_then(|g| g.skill_level);
            return Ok(BasicFaceitData {
                name: lookup.profile.nickname,
                level,
                avatar: lookup.profile.avatar,
                link: lookup.profile.profile_url,
                banned,
                challenger,
            });
        }

        let basic_key = format!("faceit:basic:{canonical}");
        let ttl = saturating_ttl_i64(self.cache.basic_ttl_secs);
        let client = self.client.clone();
        let ident_owned = identifier.trim().to_owned();

        let result = Box::pin(self.cache_wrap(&basic_key, ttl, || async move {
            Box::pin(fetch_and_build_basic(&client, &ident_owned)).await
        }))
        .await;

        if matches!(result, Err(FaceitServiceError::NotFound)) {
            self.redis.set_json(&neg_key, &true, 30).await;
        }
        result
    }

    pub async fn get_lookup_data(
        &self,
        identifier: &str,
        proxy_prefix: &str,
    ) -> Result<FaceitLookupResult, FaceitServiceError> {
        let canonical = canonical_identifier_key(identifier);
        let cache_key = format!("faceit:lookup:{canonical}");
        let ttl = saturating_ttl_i64(self.cache.lookup_ttl_secs);
        let client = self.client.clone();
        let ident_owned = identifier.trim().to_owned();

        let mut lookup = Box::pin(self.cache_wrap(&cache_key, ttl, || async move {
            Box::pin(fetch_and_build_lookup(&client, &ident_owned)).await
        }))
        .await?;

        apply_proxy_urls(&mut lookup.profile, proxy_prefix);
        Ok(lookup)
    }

    pub async fn get_internal_lookup_data(
        &self,
        identifier: &str,
        proxy_prefix: &str,
    ) -> Result<FaceitInternalLookupResult, FaceitServiceError> {
        let raw_player = fetch_raw_player(&self.client, identifier.trim()).await?;
        let raw_value =
            serde_json::to_value(&raw_player).map_err(|_| FaceitServiceError::Transport)?;
        let lookup = Box::pin(self.get_lookup_data(identifier, proxy_prefix)).await?;
        Ok(FaceitInternalLookupResult {
            lookup,
            raw: raw_value,
        })
    }

    pub async fn get_avatar_data(
        &self,
        identifier: &str,
        proxy_prefix: &str,
    ) -> Result<FaceitAvatarData, FaceitServiceError> {
        let lookup = Box::pin(self.get_lookup_data(identifier, proxy_prefix)).await?;
        let encoded_nick = percent_encode_segment(&lookup.profile.nickname);
        let base = proxy_prefix.trim_end_matches('/');
        let proxy_json_url = format!("{base}/{encoded_nick}?format=json");

        Ok(FaceitAvatarData {
            avatar: lookup.profile.avatar,
            cover_image: lookup.profile.cover_image,
            proxy_avatar_url: lookup.profile.proxy_avatar_url,
            proxy_cover_url: lookup.profile.proxy_cover_url,
            proxy_json_url,
        })
    }

    pub async fn get_game_server_player_summary(
        &self,
        steam_id: &str,
    ) -> Result<FaceitGameServerPlayerSummary, FaceitServiceError> {
        let trimmed = steam_id.trim();
        let canonical = canonical_identifier_key(trimmed);
        let cache_key = format!("faceit:server:{canonical}");
        let ttl = saturating_ttl_i64(self.cache.profile_ttl_secs);
        let client = self.client.clone();
        let steam_owned = trimmed.to_owned();

        Box::pin(self.cache_wrap(&cache_key, ttl, || async move {
            match Box::pin(fetch_and_build_lookup(&client, &steam_owned)).await {
                Ok(lookup) => Ok(build_server_summary_from_lookup(&steam_owned, &lookup)),
                Err(FaceitServiceError::NotFound) => Ok(empty_server_summary(&steam_owned)),
                Err(err) => Err(err),
            }
        }))
        .await
    }

    pub async fn get_batch_game_server_summary(
        &self,
        steam_ids: &[String],
    ) -> Result<BTreeMap<String, FaceitGameServerPlayerSummary>, FaceitServiceError> {
        let mut unique = HashSet::new();
        let mut targets = Vec::new();

        for raw in steam_ids {
            let trimmed = raw.trim();
            if !trimmed.is_empty() && unique.insert(trimmed.to_owned()) {
                targets.push(trimmed.to_owned());
            }
        }

        let target_count = targets.len();
        let mut results = BTreeMap::new();
        let mut set = JoinSet::new();

        for steam_id in targets {
            let service = self.clone();
            set.spawn(async move {
                let res = Box::pin(service.get_game_server_player_summary(&steam_id)).await;
                (steam_id, res)
            });
        }

        let mut first_error: Option<FaceitServiceError> = None;
        while let Some(joined) = set.join_next().await {
            if let Ok((steam_id, res)) = joined {
                match res {
                    Ok(summary) => {
                        results.insert(steam_id, summary);
                    }
                    Err(FaceitServiceError::NotConfigured) => {
                        return Err(FaceitServiceError::NotConfigured);
                    }
                    Err(err) => {
                        if first_error.is_none() {
                            first_error = Some(err);
                        }
                    }
                }
            }
        }

        if results.is_empty()
            && target_count > 0
            && let Some(err) = first_error
        {
            return Err(err);
        }

        Ok(results)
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
    ) -> Result<T, FaceitServiceError>
    where
        T: Serialize + DeserializeOwned + Sync,
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<T, FaceitServiceError>>,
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
                    sonic_rs::to_string(&computed).map_err(|_| FaceitServiceError::Transport)?;
                redis.set_json(&key_owned, &computed, ttl_secs).await;
                Ok(Arc::new(json))
            })
            .await
            .map_err(|err: Arc<FaceitServiceError>| *err)?;

        sonic_rs::from_str(&raw).map_err(|_| FaceitServiceError::Transport)
    }
}

async fn fetch_raw_player(
    client: &FaceitApiClient,
    identifier: &str,
) -> Result<RawFaceitPlayerResponse, FaceitServiceError> {
    let resolved = classify_faceit_identifier(identifier);
    let response = match resolved.kind {
        FaceitIdentifierKind::Guid => client.get_player_by_id(&resolved.value).await,
        FaceitIdentifierKind::SteamId64 => client.get_player_by_steam_id(&resolved.value).await,
        FaceitIdentifierKind::Nickname => client.get_player_by_nickname(&resolved.value).await,
    }
    .map_err(FaceitServiceError::from)?;

    response.ok_or(FaceitServiceError::NotFound)
}

async fn fetch_and_build_basic(
    client: &FaceitApiClient,
    identifier: &str,
) -> Result<BasicFaceitData, FaceitServiceError> {
    let raw = fetch_raw_player(client, identifier).await?;
    let encoded = percent_encode_segment(&raw.nickname);
    let cs2_game = raw.games.as_ref().and_then(|g| g.get("cs2"));
    let level = cs2_game.and_then(|cs2| cs2.skill_level);
    let is_level_10 = level == Some(10);
    let region = normalize_faceit_region(
        cs2_game.and_then(|g| g.region.as_deref()),
        raw.country.as_deref(),
    );
    let player_id = raw.player_id.clone();
    let ranking_fut = async {
        match (is_level_10, region.as_deref()) {
            (true, Some(reg)) => client.get_player_ranking(&player_id, reg, None).await,
            _ => None,
        }
    };
    let (raw_bans_res, raw_ranking) =
        tokio::join!(client.get_player_bans(&raw.player_id), ranking_fut);
    let raw_bans = raw_bans_res.ok().flatten();
    let banned = build_bans_data(raw_bans.as_ref()).is_banned;
    let region_position = raw_ranking
        .as_ref()
        .and_then(|r| r.position)
        .filter(|&p| p > 0);
    let challenger = is_level_10 && region_position.is_some_and(|p| p <= 1000);
    Ok(BasicFaceitData {
        name: raw.nickname,
        level,
        avatar: raw.avatar.filter(|s| !s.is_empty()),
        link: format!("https://www.faceit.com/en/players/{encoded}"),
        banned,
        challenger,
    })
}

async fn fetch_and_build_lookup(
    client: &FaceitApiClient,
    identifier: &str,
) -> Result<FaceitLookupResult, FaceitServiceError> {
    let raw_player = fetch_raw_player(client, identifier).await?;
    let player_id = raw_player.player_id.clone();
    let cs2_game = raw_player.games.as_ref().and_then(|g| g.get("cs2"));
    let is_level_10 = cs2_game.and_then(|g| g.skill_level) == Some(10);
    let region = normalize_faceit_region(
        cs2_game.and_then(|g| g.region.as_deref()),
        raw_player.country.as_deref(),
    );
    let recent_limit = client.settings().recent_matches_limit.max(1);

    let region_fut = async {
        match (is_level_10, region.as_deref()) {
            (true, Some(reg)) => client.get_player_ranking(&player_id, reg, None).await,
            _ => None,
        }
    };
    let country_fut = async {
        match (
            is_level_10,
            region.as_deref(),
            raw_player.country.as_deref(),
        ) {
            (true, Some(reg), Some(country)) => {
                client
                    .get_player_ranking(&player_id, reg, Some(country))
                    .await
            }
            _ => None,
        }
    };

    let (raw_stats_res, raw_bans_res, raw_history_res, raw_ranking, raw_country_ranking) = tokio::join!(
        client.get_player_cs2_stats(&player_id),
        client.get_player_bans(&player_id),
        client.get_player_match_history(&player_id, recent_limit),
        region_fut,
        country_fut,
    );

    let raw_stats = raw_stats_res.ok().flatten();
    let raw_bans = raw_bans_res.ok().flatten();
    let raw_history = raw_history_res.ok().flatten();

    let match_stats_map =
        fetch_recent_match_stats(client, raw_history.as_ref(), recent_limit).await;

    Ok(FaceitLookupResult {
        profile: build_profile_data(&raw_player),
        game: build_game_data(
            &raw_player,
            raw_ranking.as_ref(),
            raw_country_ranking.as_ref(),
            region,
        ),
        stats: build_stats_data(
            raw_stats.as_ref(),
            raw_history.as_ref(),
            &match_stats_map,
            &player_id,
            recent_limit,
        ),
        bans: build_bans_data(raw_bans.as_ref()),
    })
}

async fn fetch_recent_match_stats(
    client: &FaceitApiClient,
    raw_history: Option<&RawFaceitMatchHistoryResponse>,
    limit: usize,
) -> HashMap<String, RawFaceitMatchStatsResponse> {
    let mut map = HashMap::new();
    let Some(items) = raw_history.and_then(|h| h.items.as_deref()) else {
        return map;
    };

    let mut set = JoinSet::new();
    for item in items.iter().take(limit) {
        if item.match_id.is_empty() {
            continue;
        }
        let match_id = item.match_id.clone();
        let client_ref = client.clone();
        set.spawn(async move {
            let stats = client_ref.get_match_stats(&match_id).await;
            (match_id, stats)
        });
    }

    while let Some(joined) = set.join_next().await {
        if let Ok((match_id, Some(stats))) = joined {
            map.insert(match_id, stats);
        }
    }

    map
}

fn build_profile_data(raw: &RawFaceitPlayerResponse) -> FaceitProfileData {
    let encoded_nick = percent_encode_segment(&raw.nickname);
    let infractions = raw.infractions.as_ref();

    FaceitProfileData {
        player_id: raw.player_id.clone(),
        nickname: raw.nickname.clone(),
        avatar: non_empty(raw.avatar.as_deref()),
        proxy_avatar_url: None,
        country: non_empty(raw.country.as_deref()).map(|c| c.to_ascii_lowercase()),
        cover_image: non_empty(raw.cover_image.as_deref()),
        cover_featured_image: non_empty(raw.cover_featured_image.as_deref()),
        proxy_cover_url: None,
        profile_url: format!("https://www.faceit.com/en/players/{encoded_nick}"),
        faceit_url: non_empty(raw.faceit_url.as_deref()).map(|u| u.replace("{lang}", "en")),
        membership_type: non_empty(raw.membership_type.as_deref()),
        memberships: raw.memberships.clone().unwrap_or_default(),
        verified: raw.verified.unwrap_or(false),
        activated_at: non_empty(raw.activated_at.as_deref()),
        steam_id64: non_empty(raw.steam_id_64.as_deref()),
        steam_nickname: non_empty(raw.steam_nickname.as_deref()),
        infractions: FaceitInfractions {
            last_infraction_date: infractions
                .and_then(|i| non_empty(i.last_infraction_date.as_deref())),
            afk: infractions.and_then(|i| i.afk).unwrap_or(0),
            leaver: infractions.and_then(|i| i.leaver).unwrap_or(0),
            qm_not_checked_in: infractions.and_then(|i| i.qm_not_checkedin).unwrap_or(0),
            qm_not_voted: infractions.and_then(|i| i.qm_not_voted).unwrap_or(0),
        },
    }
}

fn apply_proxy_urls(profile: &mut FaceitProfileData, proxy_prefix: &str) {
    let base = proxy_prefix.trim_end_matches('/');
    let encoded_nick = percent_encode_segment(&profile.nickname);
    profile.proxy_avatar_url = profile
        .avatar
        .as_ref()
        .map(|_| format!("{base}/{encoded_nick}"));
    profile.proxy_cover_url = profile
        .cover_image
        .as_ref()
        .map(|_| format!("{base}/{encoded_nick}?type=cover"));
}

fn build_game_data(
    raw: &RawFaceitPlayerResponse,
    ranking: Option<&RawFaceitPlayerRankingResponse>,
    country_ranking: Option<&RawFaceitPlayerRankingResponse>,
    region: Option<String>,
) -> Option<FaceitGameData> {
    let cs2_game = raw.games.as_ref()?.get("cs2")?;
    let skill_level = cs2_game.skill_level;
    let region_position = ranking.and_then(|r| r.position).filter(|&p| p > 0);
    let country_position = country_ranking.and_then(|r| r.position).filter(|&p| p > 0);
    let global_position = ranking.and_then(|r| r.global_position).filter(|&p| p > 0);

    let challenger = skill_level == Some(10) && region_position.is_some_and(|p| p <= 1000);

    let ranking_data =
        if region_position.is_some() || country_position.is_some() || global_position.is_some() {
            Some(FaceitRankingData {
                region_position,
                country_position,
                global_position,
            })
        } else {
            None
        };

    Some(FaceitGameData {
        game_player_id: non_empty(cs2_game.game_player_id.as_deref()),
        game_player_name: non_empty(cs2_game.game_player_name.as_deref()),
        region,
        skill_level,
        skill_level_label: non_empty(cs2_game.skill_level_label.as_deref()),
        faceit_elo: cs2_game.faceit_elo,
        game_profile_id: non_empty(cs2_game.game_profile_id.as_deref()),
        challenger,
        ranking: ranking_data,
    })
}

fn build_bans_data(raw: Option<&RawFaceitBansResponse>) -> FaceitBansData {
    let items = raw.and_then(|r| r.items.as_deref()).unwrap_or(&[]);
    let now = chrono::Utc::now();

    let all_bans: Vec<FaceitBanItem> = items
        .iter()
        .map(|item| {
            let ends_at = non_empty(item.ends_at.as_deref());
            let expired = ends_at
                .as_deref()
                .and_then(|ts| DateTime::parse_from_rfc3339(ts).ok())
                .is_some_and(|dt| dt.with_timezone(&chrono::Utc) <= now);

            FaceitBanItem {
                reason: non_empty(item.reason.as_deref()),
                starts_at: non_empty(item.starts_at.as_deref()),
                ends_at,
                ban_type: non_empty(item.ban_type.as_deref()),
                expired,
            }
        })
        .collect();

    let active_ban = all_bans.iter().find(|b| !b.expired).cloned();

    FaceitBansData {
        is_banned: active_ban.is_some(),
        active_ban,
        all_bans,
    }
}

fn build_stats_data(
    raw: Option<&RawFaceitCs2StatsResponse>,
    raw_history: Option<&RawFaceitMatchHistoryResponse>,
    match_stats_map: &HashMap<String, RawFaceitMatchStatsResponse>,
    player_id: &str,
    recent_limit: usize,
) -> Option<FaceitStatsData> {
    let stats_res = raw?;
    let lifetime = stats_res.lifetime.as_ref()?;
    let segments = stats_res.segments.as_deref().unwrap_or(&[]);

    let mut recent_results = extract_recent_results(lifetime.get("Recent Results"));

    let adr = first_stat_str(lifetime, &["Average ADR", "ADR", "ADR Ratio"])
        .or_else(|| weighted_segment_avg(segments, &["Average ADR", "ADR"], 1));
    let kr_ratio = first_stat_str(lifetime, &["K/R Ratio", "Average K/R Ratio"])
        .or_else(|| weighted_segment_avg(segments, &["K/R Ratio", "Average K/R Ratio"], 2));
    let udr = first_stat_str(
        lifetime,
        &["Utility Damage per Round", "UDR", "Average Utility Damage"],
    )
    .or_else(|| {
        weighted_segment_avg(
            segments,
            &["Utility Damage per Round", "UDR", "Average Utility Damage"],
            1,
        )
    });
    let clutch = first_stat_str(
        lifetime,
        &["Clutches", "1v1 Wins", "1v1 Win Rate %", "Clutch 1v1/2"],
    )
    .or_else(|| compute_segment_clutch_summary(segments));

    let last_match_at = raw_history
        .and_then(|h| h.items.as_deref())
        .and_then(|items| items.first())
        .and_then(|m| m.finished_at.or(m.started_at))
        .and_then(unix_to_iso);

    let recent_matches = build_recent_matches(
        raw_history,
        match_stats_map,
        player_id,
        &recent_results,
        recent_limit,
    );

    if !recent_matches.is_empty() {
        let derived_results: Vec<String> = recent_matches
            .iter()
            .filter_map(|m| m.result.clone())
            .collect();
        if !derived_results.is_empty() {
            recent_results = derived_results;
        }
    }

    Some(FaceitStatsData {
        win_rate: first_stat_str(lifetime, &["Win Rate %"]),
        wins: first_stat_str(lifetime, &["Wins"]),
        matches: first_stat_str(lifetime, &["Matches"]),
        kd_ratio: first_stat_str(lifetime, &["Average K/D Ratio", "K/D Ratio"]),
        headshot_percentage: first_stat_str(
            lifetime,
            &["Average Headshots %", "Total Headshots %", "Headshots %"],
        ),
        average_kills: first_stat_str(lifetime, &["Average Kills"]),
        average_deaths: first_stat_str(lifetime, &["Average Deaths"]),
        average_assists: first_stat_str(lifetime, &["Average Assists"]),
        average_kd_ratio: first_stat_str(lifetime, &["Average K/D Ratio"]),
        average_headshots: first_stat_str(lifetime, &["Average Headshots %"]),
        longest_win_streak: first_stat_str(
            lifetime,
            &["Longest Win Streak", "Longest Winning Streak"],
        ),
        current_win_streak: first_stat_str(
            lifetime,
            &["Current Win Streak", "Current Winning Streak"],
        ),
        adr,
        udr,
        clutch,
        kr_ratio,
        last_match_at,
        recent_results,
        recent_matches,
    })
}

fn build_recent_matches(
    raw_history: Option<&RawFaceitMatchHistoryResponse>,
    match_stats_map: &HashMap<String, RawFaceitMatchStatsResponse>,
    player_id: &str,
    fallback_results: &[String],
    limit: usize,
) -> Vec<FaceitRecentMatch> {
    let Some(items) = raw_history.and_then(|h| h.items.as_deref()) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for (idx, item) in items.iter().take(limit).enumerate() {
        if item.match_id.is_empty() {
            continue;
        }

        let round = match_stats_map
            .get(&item.match_id)
            .and_then(|m| m.rounds.as_deref())
            .and_then(|rounds| rounds.first());

        let mut player_stats: Option<&HashMap<String, serde_json::Value>> = None;
        let mut team_win: Option<String> = None;

        if let Some(teams) = round.and_then(|r| r.teams.as_deref()) {
            for team in teams {
                let found = team
                    .players
                    .as_deref()
                    .unwrap_or(&[])
                    .iter()
                    .find(|p| p.player_id.as_deref() == Some(player_id));
                if let Some(player) = found {
                    player_stats = player.player_stats.as_ref();
                    team_win = team
                        .team_stats
                        .as_ref()
                        .and_then(|ts| first_stat_str(ts, &["team_win", "Team Win"]));
                    break;
                }
            }
        }

        let result = match team_win.as_deref() {
            Some("1") => Some(String::from("W")),
            Some("0") => Some(String::from("L")),
            _ => fallback_results.get(idx).cloned(),
        };

        let raw_map = round.and_then(|r| {
            r.round_stats
                .as_ref()
                .and_then(|rs| first_stat_str(rs, &["Map", "map"]))
                .or_else(|| r.map.clone())
        });
        let score = round
            .and_then(|r| r.round_stats.as_ref())
            .and_then(|rs| first_stat_str(rs, &["Score", "score"]));

        let kills = player_stats.and_then(|ps| first_stat_str(ps, &["Kills"]));
        let deaths = player_stats.and_then(|ps| first_stat_str(ps, &["Deaths"]));
        let assists = player_stats.and_then(|ps| first_stat_str(ps, &["Assists"]));
        let kd_ratio = player_stats
            .and_then(|ps| first_stat_str(ps, &["K/D Ratio"]))
            .or_else(|| compute_kd_from_strings(kills.as_deref(), deaths.as_deref()));
        let headshots_percent = player_stats.and_then(|ps| first_stat_str(ps, &["Headshots %"]));
        let adr = player_stats.and_then(|ps| first_stat_str(ps, &["ADR", "Average ADR"]));

        out.push(FaceitRecentMatch {
            match_id: item.match_id.clone(),
            result,
            map: format_map_name(raw_map.as_deref()),
            score,
            kills,
            deaths,
            assists,
            kd_ratio,
            headshots_percent,
            adr,
            match_url: format!("https://www.faceit.com/en/cs2/room/{}", item.match_id),
            started_at: item.started_at.and_then(unix_to_iso),
        });
    }

    out
}

const SERVER_RECENT_RESULTS_LIMIT: usize = 5;

fn build_server_summary_from_lookup(
    steam_id: &str,
    lookup: &FaceitLookupResult,
) -> FaceitGameServerPlayerSummary {
    let stats = lookup.stats.as_ref();
    let kd = stats
        .and_then(|s| s.kd_ratio.as_deref())
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite());
    let win_rate = stats
        .and_then(|s| s.win_rate.as_deref())
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite());
    let matches = stats
        .and_then(|s| s.matches.as_deref())
        .and_then(|v| v.parse::<u64>().ok());
    let recent_results = stats.map_or_else(Vec::new, |s| {
        s.recent_results
            .iter()
            .take(SERVER_RECENT_RESULTS_LIMIT)
            .cloned()
            .collect()
    });

    FaceitGameServerPlayerSummary {
        steam_id64: steam_id.to_owned(),
        faceit_id: Some(lookup.profile.player_id.clone()),
        nickname: Some(lookup.profile.nickname.clone()),
        level: lookup.game.as_ref().and_then(|g| g.skill_level),
        elo: lookup.game.as_ref().and_then(|g| g.faceit_elo),
        avatar: lookup.profile.avatar.clone(),
        kd,
        win_rate,
        matches,
        banned: lookup.bans.is_banned,
        challenger: lookup.game.as_ref().is_some_and(|g| g.challenger),
        adr: stats.and_then(|s| s.adr.clone()),
        recent_results,
    }
}

fn empty_server_summary(steam_id: &str) -> FaceitGameServerPlayerSummary {
    FaceitGameServerPlayerSummary {
        steam_id64: steam_id.to_owned(),
        faceit_id: None,
        nickname: None,
        level: None,
        elo: None,
        avatar: None,
        kd: None,
        win_rate: None,
        matches: None,
        banned: false,
        challenger: false,
        adr: None,
        recent_results: Vec::new(),
    }
}

fn extract_recent_results(val: Option<&serde_json::Value>) -> Vec<String> {
    let Some(raw) = val else {
        return Vec::new();
    };

    if let Some(arr) = raw.as_array() {
        return arr
            .iter()
            .filter_map(value_to_string)
            .map(|token| {
                if token == "1" {
                    String::from("W")
                } else {
                    String::from("L")
                }
            })
            .collect();
    }

    if let Some(text) = raw.as_str() {
        if let Ok(parsed) = serde_json::from_str::<Vec<serde_json::Value>>(text) {
            return parsed
                .iter()
                .filter_map(value_to_string)
                .map(|token| {
                    if token == "1" {
                        String::from("W")
                    } else {
                        String::from("L")
                    }
                })
                .collect();
        }
        return text
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .map(|token| {
                if token == "1" {
                    String::from("W")
                } else {
                    String::from("L")
                }
            })
            .collect();
    }

    Vec::new()
}

fn weighted_segment_avg(
    segments: &[crate::features::faceit::client::RawFaceitStatsSegment],
    keys: &[&str],
    precision: usize,
) -> Option<String> {
    let mut weighted_sum = 0.0_f64;
    let mut total_matches = 0.0_f64;

    for seg in segments {
        let Some(stats) = seg.stats.as_ref() else {
            continue;
        };
        let matches = first_stat_str(stats, &["Matches"])
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        let value = first_stat_str(stats, keys)
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0);

        if matches > 0 && value > 0.0 && value.is_finite() {
            #[allow(clippy::cast_precision_loss)]
            let matches_f64 = matches as f64;
            weighted_sum += value * matches_f64;
            total_matches += matches_f64;
        }
    }

    if total_matches > 0.0 {
        Some(format!(
            "{:.prec$}",
            weighted_sum / total_matches,
            prec = precision
        ))
    } else {
        None
    }
}

fn compute_segment_clutch_summary(
    segments: &[crate::features::faceit::client::RawFaceitStatsSegment],
) -> Option<String> {
    let mut total_1v1 = 0_u64;
    let mut total_1v2 = 0_u64;

    for seg in segments {
        let Some(stats) = seg.stats.as_ref() else {
            continue;
        };
        total_1v1 = total_1v1.saturating_add(
            first_stat_str(stats, &["1v1 Wins", "1v1s Won"])
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0),
        );
        total_1v2 = total_1v2.saturating_add(
            first_stat_str(stats, &["1v2 Wins", "1v2s Won"])
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0),
        );
    }

    if total_1v1 > 0 || total_1v2 > 0 {
        Some(format!("{total_1v1} / {total_1v2}"))
    } else {
        None
    }
}

fn compute_kd_from_strings(kills: Option<&str>, deaths: Option<&str>) -> Option<String> {
    let k = kills?.parse::<u64>().ok()?;
    let d = deaths?.parse::<u64>().ok()?;
    if d == 0 {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let ratio = (k as f64) / (d as f64);
    Some(format!("{ratio:.2}"))
}

fn first_stat_str(map: &HashMap<String, serde_json::Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(val) = map.get(*key).and_then(value_to_string) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn value_to_string(val: &serde_json::Value) -> Option<String> {
    match val {
        serde_json::Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        }
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn non_empty(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn unix_to_iso(ts: i64) -> Option<String> {
    if ts <= 0 {
        return None;
    }
    DateTime::from_timestamp(ts, 0).map(|dt| dt.to_rfc3339_opts(SecondsFormat::Secs, true))
}

fn canonical_identifier_key(identifier: &str) -> String {
    let resolved = classify_faceit_identifier(identifier);
    let prefix = match resolved.kind {
        FaceitIdentifierKind::Guid => "guid",
        FaceitIdentifierKind::SteamId64 => "steam",
        FaceitIdentifierKind::Nickname => "nick",
    };
    format!("{prefix}:{}", resolved.value.to_ascii_lowercase())
}

fn saturating_ttl_i64(secs: u64) -> i64 {
    i64::try_from(secs).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::{build_server_summary_from_lookup, empty_server_summary};
    use crate::features::faceit::dto::{
        FaceitBansData, FaceitGameData, FaceitInfractions, FaceitLookupResult, FaceitProfileData,
        FaceitStatsData,
    };

    #[test]
    fn server_summary_caps_recent_results_to_five() {
        let lookup = FaceitLookupResult {
            profile: FaceitProfileData {
                player_id: String::from("player-1"),
                nickname: String::from("s1mple"),
                avatar: Some(String::from("https://example.com/avatar.jpg")),
                proxy_avatar_url: None,
                country: Some(String::from("ua")),
                cover_image: None,
                cover_featured_image: None,
                proxy_cover_url: None,
                profile_url: String::from("https://www.faceit.com/en/players/s1mple"),
                faceit_url: None,
                membership_type: None,
                memberships: Vec::new(),
                verified: false,
                activated_at: None,
                steam_id64: Some(String::from("76561198028175941")),
                steam_nickname: None,
                infractions: FaceitInfractions {
                    last_infraction_date: None,
                    afk: 0,
                    leaver: 0,
                    qm_not_checked_in: 0,
                    qm_not_voted: 0,
                },
            },
            game: Some(FaceitGameData {
                game_player_id: Some(String::from("76561198028175941")),
                game_player_name: None,
                region: Some(String::from("EU")),
                skill_level: Some(10),
                skill_level_label: None,
                faceit_elo: Some(3200),
                game_profile_id: None,
                challenger: true,
                ranking: None,
            }),
            stats: Some(FaceitStatsData {
                win_rate: Some(String::from("55")),
                wins: None,
                matches: Some(String::from("1200")),
                kd_ratio: Some(String::from("1.32")),
                headshot_percentage: None,
                average_kills: None,
                average_deaths: None,
                average_assists: None,
                average_kd_ratio: None,
                average_headshots: None,
                longest_win_streak: None,
                current_win_streak: None,
                adr: Some(String::from("88.4")),
                udr: None,
                clutch: None,
                kr_ratio: None,
                last_match_at: None,
                recent_results: vec![
                    String::from("W"),
                    String::from("L"),
                    String::from("W"),
                    String::from("W"),
                    String::from("L"),
                    String::from("W"),
                    String::from("L"),
                ],
                recent_matches: Vec::new(),
            }),
            bans: FaceitBansData {
                is_banned: false,
                active_ban: None,
                all_bans: Vec::new(),
            },
        };

        let summary = build_server_summary_from_lookup("76561198028175941", &lookup);
        assert_eq!(summary.recent_results, vec!["W", "L", "W", "W", "L"]);

        let empty = empty_server_summary("76561198028175941");
        assert_eq!(empty.recent_results, Vec::<String>::new());
    }
}
