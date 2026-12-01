use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use chrono::{DateTime, SecondsFormat};
use reqwest::{Client, Response, StatusCode};
use serde::Deserialize;
use tokio::sync::Semaphore;

use crate::features::steam::dto::{
    SteamBansData, SteamCurrentGameData, SteamDetailsData, SteamFriendsData, SteamGamesData,
    SteamPlaytimeData,
};
use crate::infra::config::SteamSettings;
use crate::infra::redis::RedisStore;

const STEAM_SEMAPHORE_KEY: &str = "semaphore:steam:global";
const MAX_RETRY_AFTER_MS: u64 = 5_000;

#[derive(Clone, Copy, Debug)]
pub enum SteamUpstreamError {
    NotConfigured,
    CircuitOpen,
    ConcurrencyLimitReached,
    HttpStatus(u16),
    Transport,
}

#[derive(Clone)]
pub struct SteamPlayerSummary {
    pub steam_id: String,
    pub persona_name: String,
    pub avatar_small_url: String,
    pub avatar_medium_url: String,
    pub avatar_full_url: String,
    pub avatar_hash: String,
    pub profile_url: String,
    pub community_visibility: u32,
    pub details: SteamDetailsData,
}

struct GlobalSlotGuard {
    redis: RedisStore,
    active: bool,
}

impl GlobalSlotGuard {
    async fn release(mut self) {
        if self.active {
            self.active = false;
            self.redis.decr(STEAM_SEMAPHORE_KEY).await;
        }
    }
}

impl Drop for GlobalSlotGuard {
    fn drop(&mut self) {
        if self.active
            && let Ok(handle) = tokio::runtime::Handle::try_current()
        {
            let redis = self.redis.clone();
            handle.spawn(async move {
                redis.decr(STEAM_SEMAPHORE_KEY).await;
            });
        }
    }
}

#[derive(Clone)]
pub struct SteamApiClient {
    http: Client,
    redis: RedisStore,
    settings: SteamSettings,
    local_semaphore: Arc<Semaphore>,
    consecutive_failures: Arc<AtomicU32>,
    circuit_open_until_ms: Arc<AtomicU64>,
    jitter_counter: Arc<AtomicU64>,
}

impl SteamApiClient {
    pub fn new(http: Client, redis: RedisStore, settings: SteamSettings) -> Self {
        let local_semaphore = Arc::new(Semaphore::new(settings.local_concurrency.max(1)));
        Self {
            http,
            redis,
            settings,
            local_semaphore,
            consecutive_failures: Arc::new(AtomicU32::new(0)),
            circuit_open_until_ms: Arc::new(AtomicU64::new(0)),
            jitter_counter: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn settings(&self) -> &SteamSettings {
        &self.settings
    }

    fn current_epoch_ms() -> u64 {
        u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or(0)
    }

    fn is_circuit_open(&self) -> bool {
        Self::current_epoch_ms() < self.circuit_open_until_ms.load(Ordering::Acquire)
    }

    fn record_success(&self) {
        self.consecutive_failures.store(0, Ordering::Release);
        self.circuit_open_until_ms.store(0, Ordering::Release);
    }

    fn record_failure(&self, sanitized_url: &str, status: Option<u16>) {
        let now = Self::current_epoch_ms();
        let until = self.circuit_open_until_ms.load(Ordering::Acquire);
        if until > 0 && until <= now {
            self.circuit_open_until_ms.store(0, Ordering::Release);
            self.consecutive_failures.store(0, Ordering::Release);
        }
        let failures = self.consecutive_failures.fetch_add(1, Ordering::AcqRel) + 1;
        if failures >= self.settings.circuit_breaker_threshold {
            let open_until = now.saturating_add(self.settings.circuit_breaker_cooldown_ms);
            self.circuit_open_until_ms
                .store(open_until, Ordering::Release);
            tracing::error!(
                failures,
                status,
                cooldown_ms = self.settings.circuit_breaker_cooldown_ms,
                url = sanitized_url,
                "Steam API circuit breaker tripped"
            );
        }
    }

    fn compute_retry_delay_ms(&self, attempt: u32, retry_after_header: Option<&str>) -> u64 {
        if let Some(raw) = retry_after_header
            && let Ok(secs) = raw.trim().parse::<u64>()
        {
            return secs.saturating_mul(1000).clamp(100, MAX_RETRY_AFTER_MS);
        }

        let exp = 1_u64.checked_shl(attempt).unwrap_or(16);
        let base = self.settings.retry_base_delay_ms.saturating_mul(exp);
        let seq = self.jitter_counter.fetch_add(1, Ordering::Relaxed);
        let jitter_range = (base / 4).max(1);
        let jitter = seq % jitter_range;
        base.saturating_add(jitter)
    }

    async fn fetch_steam_api(
        &self,
        path: &str,
        params: &[(&str, &str)],
        treat_auth_as_private: bool,
    ) -> Result<Option<Response>, SteamUpstreamError> {
        let base = self.settings.api_base_url.trim_end_matches('/');
        let full_url = format!("{base}{path}");

        if self.is_circuit_open() {
            tracing::warn!(url = %full_url, "Steam API circuit open");
            return Err(SteamUpstreamError::CircuitOpen);
        }

        let _permit = self
            .local_semaphore
            .acquire()
            .await
            .map_err(|_| SteamUpstreamError::ConcurrencyLimitReached)?;

        let global_count = self
            .redis
            .incr_with_ttl(STEAM_SEMAPHORE_KEY, self.settings.semaphore_ttl_secs)
            .await;

        let guard = GlobalSlotGuard {
            redis: self.redis.clone(),
            active: global_count.is_some(),
        };

        if let Some(count) = global_count
            && count > self.settings.global_concurrency
        {
            tracing::warn!(
                count,
                limit = self.settings.global_concurrency,
                "Global Steam slot limit reached"
            );
            guard.release().await;
            return Err(SteamUpstreamError::ConcurrencyLimitReached);
        }

        let result = self
            .execute_with_retries(&full_url, params, treat_auth_as_private)
            .await;
        guard.release().await;
        result
    }

    async fn execute_with_retries(
        &self,
        url: &str,
        params: &[(&str, &str)],
        treat_auth_as_private: bool,
    ) -> Result<Option<Response>, SteamUpstreamError> {
        let request_url = build_url_with_params(url, params);
        let mut attempt = 0u32;

        loop {
            if self.is_circuit_open() {
                return Err(SteamUpstreamError::CircuitOpen);
            }

            match self.http.get(&request_url).send().await {
                Ok(response) => {
                    let status = response.status();
                    if status.is_success() {
                        self.record_success();
                        return Ok(Some(response));
                    }

                    if treat_auth_as_private
                        && (status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN)
                    {
                        self.record_success();
                        return Ok(None);
                    }

                    let retryable =
                        status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
                    if retryable && attempt < self.settings.max_retries {
                        let retry_after = response
                            .headers()
                            .get(reqwest::header::RETRY_AFTER)
                            .and_then(|v| v.to_str().ok());
                        let delay_ms = self.compute_retry_delay_ms(attempt, retry_after);
                        attempt += 1;
                        tracing::warn!(
                            status = status.as_u16(),
                            attempt,
                            delay_ms,
                            url,
                            "Retrying Steam API request"
                        );
                        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                        continue;
                    }

                    if should_trip_circuit(status) {
                        self.record_failure(url, Some(status.as_u16()));
                    }
                    tracing::warn!(status = status.as_u16(), url, "Steam API request failed");
                    return Err(SteamUpstreamError::HttpStatus(status.as_u16()));
                }
                Err(err) => {
                    let sanitized = err.without_url();
                    if attempt < self.settings.max_retries {
                        let delay_ms = self.compute_retry_delay_ms(attempt, None);
                        attempt += 1;
                        tracing::warn!(
                            error = %sanitized,
                            attempt,
                            delay_ms,
                            url,
                            "Retrying Steam API transport error"
                        );
                        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                        continue;
                    }

                    self.record_failure(url, None);
                    tracing::warn!(error = %sanitized, url, "Steam API transport failure");
                    return Err(SteamUpstreamError::Transport);
                }
            }
        }
    }

    pub async fn resolve_vanity_url(
        &self,
        slug: &str,
    ) -> Result<Option<String>, SteamUpstreamError> {
        let Some(api_key) = self.settings.api_key.as_deref() else {
            return Err(SteamUpstreamError::NotConfigured);
        };
        let Some(response) = self
            .fetch_steam_api(
                "/ISteamUser/ResolveVanityURL/v0001/",
                &[("key", api_key), ("vanityurl", slug)],
                false,
            )
            .await?
        else {
            return Ok(None);
        };

        let body: VanityApiResponse = response
            .json()
            .await
            .map_err(|_| SteamUpstreamError::Transport)?;
        let Some(inner) = body.response else {
            return Ok(None);
        };
        if inner.success == Some(1) {
            Ok(inner
                .steamid
                .filter(|id| crate::features::steam::steam_id::is_steam_id64(id)))
        } else {
            Ok(None)
        }
    }

    pub async fn get_player_summary(
        &self,
        steam_id: &str,
    ) -> Result<Option<SteamPlayerSummary>, SteamUpstreamError> {
        let Some(api_key) = self.settings.api_key.as_deref() else {
            tracing::warn!("STEAM_API_KEY is not configured");
            return Err(SteamUpstreamError::NotConfigured);
        };

        let Some(response) = self
            .fetch_steam_api(
                "/ISteamUser/GetPlayerSummaries/v0002/",
                &[("key", api_key), ("steamids", steam_id)],
                false,
            )
            .await?
        else {
            return Ok(None);
        };

        let body: PlayerSummariesApiResponse = response
            .json()
            .await
            .map_err(|_| SteamUpstreamError::Transport)?;
        let Some(player) = body
            .response
            .and_then(|inner| inner.players)
            .and_then(|players| players.into_iter().next())
        else {
            return Ok(None);
        };

        Ok(Some(map_player_summary(player, steam_id)))
    }

    pub async fn get_player_bans(&self, steam_id: &str) -> Option<SteamBansData> {
        let api_key = self.settings.api_key.as_deref()?;
        let response = self
            .fetch_steam_api(
                "/ISteamUser/GetPlayerBans/v1/",
                &[("key", api_key), ("steamids", steam_id)],
                false,
            )
            .await
            .ok()??;

        let body: PlayerBansApiResponse = response.json().await.ok()?;
        let ban = body.players?.into_iter().next()?;

        let community_banned = ban.community_banned.unwrap_or(false);
        let vac_banned = ban.vac_banned.unwrap_or(false);
        let number_of_vac_bans = ban.number_of_vac_bans.unwrap_or(0);
        let number_of_game_bans = ban.number_of_game_bans.unwrap_or(0);
        let days_since_last_ban = ban.days_since_last_ban.unwrap_or(0);
        let economy_ban = ban
            .economy_ban
            .filter(|val| !val.is_empty())
            .unwrap_or_else(|| String::from("none"));

        let has_bans =
            community_banned || vac_banned || number_of_game_bans > 0 || economy_ban != "none";

        Some(SteamBansData {
            has_bans,
            community_banned,
            vac_banned,
            number_of_vac_bans,
            number_of_game_bans,
            days_since_last_ban,
            economy_ban,
        })
    }

    pub async fn get_player_friends(&self, steam_id: &str) -> SteamFriendsData {
        let Some(api_key) = self.settings.api_key.as_deref() else {
            return private_friends();
        };

        let Ok(Some(response)) = self
            .fetch_steam_api(
                "/ISteamUser/GetFriendList/v0001/",
                &[
                    ("key", api_key),
                    ("steamid", steam_id),
                    ("relationship", "friend"),
                ],
                true,
            )
            .await
        else {
            return private_friends();
        };

        let Ok(body) = response.json::<FriendsApiResponse>().await else {
            return private_friends();
        };

        match body.friendslist.and_then(|list| list.friends) {
            Some(friends) => SteamFriendsData {
                total: friends.len(),
                is_private: false,
            },
            None => private_friends(),
        }
    }

    pub async fn get_player_level(&self, steam_id: &str) -> Option<u64> {
        let api_key = self.settings.api_key.as_deref()?;
        let response = self
            .fetch_steam_api(
                "/IPlayerService/GetSteamLevel/v1/",
                &[("key", api_key), ("steamid", steam_id)],
                false,
            )
            .await
            .ok()??;

        let body: PlayerLevelApiResponse = response.json().await.ok()?;
        body.response?.player_level
    }

    pub async fn get_player_games(&self, steam_id: &str) -> SteamGamesData {
        let Some(api_key) = self.settings.api_key.as_deref() else {
            return private_games();
        };

        let Ok(Some(response)) = self
            .fetch_steam_api(
                "/IPlayerService/GetOwnedGames/v0001/",
                &[
                    ("key", api_key),
                    ("steamid", steam_id),
                    ("include_appinfo", "1"),
                    ("include_played_free_games", "1"),
                    ("include_free_sub", "1"),
                    ("skip_unvetted_apps", "0"),
                ],
                false,
            )
            .await
        else {
            return private_games();
        };

        let Ok(body) = response.json::<OwnedGamesApiResponse>().await else {
            return private_games();
        };

        let Some(inner) = body.response else {
            return private_games();
        };

        let len = inner.games.as_ref().map_or(0, Vec::len);
        let total = inner.game_count.unwrap_or(0).max(len);
        SteamGamesData {
            total,
            is_private: false,
        }
    }

    pub async fn get_player_badges_and_xp(&self, steam_id: &str) -> (Option<u64>, Option<u64>) {
        let Some(api_key) = self.settings.api_key.as_deref() else {
            return (None, None);
        };

        let Ok(Some(response)) = self
            .fetch_steam_api(
                "/IPlayerService/GetBadges/v1/",
                &[("key", api_key), ("steamid", steam_id)],
                false,
            )
            .await
        else {
            return (None, None);
        };

        let Ok(body) = response.json::<BadgesApiResponse>().await else {
            return (None, None);
        };

        match body.response {
            Some(inner) => (inner.player_xp, inner.player_xp_needed_to_level_up),
            None => (None, None),
        }
    }

    pub async fn get_player_playtime(&self, steam_id: &str) -> SteamPlaytimeData {
        let Some(api_key) = self.settings.api_key.as_deref() else {
            return private_playtime();
        };

        let recent_params = [("key", api_key), ("steamid", steam_id), ("count", "0")];
        let owned_params = [
            ("key", api_key),
            ("steamid", steam_id),
            ("include_appinfo", "1"),
            ("include_played_free_games", "1"),
            ("include_free_sub", "1"),
            ("skip_unvetted_apps", "0"),
        ];

        let (recent_res, owned_res) = tokio::join!(
            self.fetch_steam_api(
                "/IPlayerService/GetRecentlyPlayedGames/v0001/",
                &recent_params,
                false,
            ),
            self.fetch_steam_api("/IPlayerService/GetOwnedGames/v0001/", &owned_params, false)
        );

        aggregate_playtime(recent_res.ok().flatten(), owned_res.ok().flatten()).await
    }
}

fn should_trip_circuit(status: StatusCode) -> bool {
    status.is_server_error()
        || status == StatusCode::TOO_MANY_REQUESTS
        || status == StatusCode::UNAUTHORIZED
        || status == StatusCode::FORBIDDEN
}

fn map_player_summary(player: PlayerSummaryRaw, fallback_steam_id: &str) -> SteamPlayerSummary {
    let persona_state = player.personastate.unwrap_or(0);
    let current_game = player.gameextrainfo.map(|name| SteamCurrentGameData {
        app_id: player
            .gameid
            .as_deref()
            .and_then(|id| id.parse::<u64>().ok())
            .unwrap_or(0),
        name,
    });

    let created_at_iso = player.timecreated.and_then(|ts| {
        DateTime::from_timestamp(ts, 0).map(|dt| dt.to_rfc3339_opts(SecondsFormat::Millis, true))
    });

    let details = SteamDetailsData {
        real_name: player.realname,
        country_code: player.loccountrycode,
        state_code: player.locstatecode,
        city_id: player.loccityid,
        created_at: player.timecreated,
        created_at_iso,
        persona_state,
        persona_state_name: parse_persona_state(persona_state).to_owned(),
        current_game,
        primary_group_id: player.primaryclanid,
    };

    SteamPlayerSummary {
        steam_id: player
            .steamid
            .filter(|id| crate::features::steam::steam_id::is_steam_id64(id))
            .unwrap_or_else(|| fallback_steam_id.to_owned()),
        persona_name: player.personaname.unwrap_or_default(),
        avatar_small_url: player.avatar.unwrap_or_default(),
        avatar_medium_url: player.avatarmedium.unwrap_or_default(),
        avatar_full_url: player.avatarfull.unwrap_or_default(),
        avatar_hash: player.avatarhash.unwrap_or_default(),
        profile_url: player.profileurl.unwrap_or_default(),
        community_visibility: player.communityvisibilitystate.unwrap_or(0),
        details,
    }
}

async fn aggregate_playtime(
    recent_res: Option<Response>,
    owned_res: Option<Response>,
) -> SteamPlaytimeData {
    let mut total_forever = 0u64;
    let mut recent_forever = 0u64;
    let mut total_2_weeks = 0u64;
    let mut cs2_recent = 0u64;
    let mut cs2_total = 0u64;
    let mut is_private = true;

    if let Some(res) = recent_res
        && let Ok(parsed) = res.json::<RecentGamesApiResponse>().await
        && let Some(games) = parsed.response.and_then(|r| r.games)
        && !games.is_empty()
    {
        is_private = false;
        for game in games {
            let mins_2w = game.playtime_2weeks.unwrap_or(0);
            total_2_weeks = total_2_weeks.saturating_add(mins_2w);
            recent_forever = recent_forever.saturating_add(game.playtime_forever.unwrap_or(0));
            if game.appid == 730 {
                cs2_recent = mins_2w;
                if let Some(forever) = game.playtime_forever {
                    cs2_total = cs2_total.max(forever);
                }
            }
        }
    }

    if let Some(res) = owned_res
        && let Ok(parsed) = res.json::<OwnedGamesApiResponse>().await
        && let Some(games) = parsed.response.and_then(|r| r.games)
        && !games.is_empty()
    {
        is_private = false;
        for game in games {
            let forever = game.playtime_forever.unwrap_or(0);
            total_forever = total_forever.saturating_add(forever);
            if game.appid == 730 {
                cs2_total = cs2_total.max(forever);
            }
        }
    }

    let effective_forever = total_forever
        .max(recent_forever)
        .max(cs2_total)
        .max(total_2_weeks);

    SteamPlaytimeData {
        total_forever_minutes: effective_forever,
        total_forever_hours: round_hours(effective_forever),
        total_2_weeks_minutes: total_2_weeks,
        total_2_weeks_hours: round_hours(total_2_weeks),
        cs2_total_minutes: cs2_total,
        cs2_total_hours: round_hours(cs2_total),
        cs2_recent_minutes: cs2_recent,
        cs2_recent_hours: round_hours(cs2_recent),
        is_private,
    }
}

const fn private_friends() -> SteamFriendsData {
    SteamFriendsData {
        total: 0,
        is_private: true,
    }
}

const fn private_games() -> SteamGamesData {
    SteamGamesData {
        total: 0,
        is_private: true,
    }
}

const fn private_playtime() -> SteamPlaytimeData {
    SteamPlaytimeData {
        total_forever_minutes: 0,
        total_forever_hours: 0.0,
        total_2_weeks_minutes: 0,
        total_2_weeks_hours: 0.0,
        cs2_total_minutes: 0,
        cs2_total_hours: 0.0,
        cs2_recent_minutes: 0,
        cs2_recent_hours: 0.0,
        is_private: true,
    }
}

#[allow(clippy::cast_precision_loss)]
fn round_hours(minutes: u64) -> f64 {
    ((minutes as f64 / 60.0) * 10.0).round() / 10.0
}

const fn parse_persona_state(state: u32) -> &'static str {
    match state {
        1 => "online",
        2 => "busy",
        3 => "away",
        4 => "snooze",
        5 => "looking_to_trade",
        6 => "looking_to_play",
        _ => "offline",
    }
}

#[derive(Deserialize)]
struct VanityApiResponse {
    response: Option<VanityApiInner>,
}

#[derive(Deserialize)]
struct VanityApiInner {
    steamid: Option<String>,
    success: Option<u32>,
}

#[derive(Deserialize)]
struct PlayerSummariesApiResponse {
    response: Option<PlayerSummariesApiInner>,
}

#[derive(Deserialize)]
struct PlayerSummariesApiInner {
    players: Option<Vec<PlayerSummaryRaw>>,
}

#[derive(Deserialize)]
struct PlayerSummaryRaw {
    steamid: Option<String>,
    personaname: Option<String>,
    avatar: Option<String>,
    avatarmedium: Option<String>,
    avatarfull: Option<String>,
    avatarhash: Option<String>,
    profileurl: Option<String>,
    communityvisibilitystate: Option<u32>,
    personastate: Option<u32>,
    realname: Option<String>,
    loccountrycode: Option<String>,
    locstatecode: Option<String>,
    loccityid: Option<u64>,
    timecreated: Option<i64>,
    primaryclanid: Option<String>,
    gameextrainfo: Option<String>,
    gameid: Option<String>,
}

#[derive(Deserialize)]
struct PlayerBansApiResponse {
    players: Option<Vec<PlayerBanRaw>>,
}

#[derive(Deserialize)]
struct PlayerBanRaw {
    #[serde(rename = "CommunityBanned")]
    community_banned: Option<bool>,
    #[serde(rename = "VACBanned")]
    vac_banned: Option<bool>,
    #[serde(rename = "NumberOfVACBans")]
    number_of_vac_bans: Option<u32>,
    #[serde(rename = "DaysSinceLastBan")]
    days_since_last_ban: Option<u32>,
    #[serde(rename = "NumberOfGameBans")]
    number_of_game_bans: Option<u32>,
    #[serde(rename = "EconomyBan")]
    economy_ban: Option<String>,
}

#[derive(Deserialize)]
struct FriendsApiResponse {
    friendslist: Option<FriendsListRaw>,
}

#[derive(Deserialize)]
struct FriendsListRaw {
    friends: Option<Vec<serde_json::Value>>,
}

#[derive(Deserialize)]
struct PlayerLevelApiResponse {
    response: Option<PlayerLevelInner>,
}

#[derive(Deserialize)]
struct PlayerLevelInner {
    player_level: Option<u64>,
}

#[derive(Deserialize)]
struct OwnedGamesApiResponse {
    response: Option<OwnedGamesInner>,
}

#[derive(Deserialize)]
struct OwnedGamesInner {
    game_count: Option<usize>,
    games: Option<Vec<OwnedGameRaw>>,
}

#[derive(Deserialize)]
struct OwnedGameRaw {
    appid: u64,
    playtime_forever: Option<u64>,
}

#[derive(Deserialize)]
struct RecentGamesApiResponse {
    response: Option<RecentGamesInner>,
}

#[derive(Deserialize)]
struct RecentGamesInner {
    games: Option<Vec<RecentGameRaw>>,
}

#[derive(Deserialize)]
struct RecentGameRaw {
    appid: u64,
    playtime_2weeks: Option<u64>,
    playtime_forever: Option<u64>,
}

#[derive(Deserialize)]
struct BadgesApiResponse {
    response: Option<BadgesInner>,
}

#[derive(Deserialize)]
struct BadgesInner {
    player_xp: Option<u64>,
    player_xp_needed_to_level_up: Option<u64>,
}

fn build_url_with_params(base_url: &str, params: &[(&str, &str)]) -> String {
    if params.is_empty() {
        return String::from(base_url);
    }

    let mut out = String::from(base_url);
    out.push(if base_url.contains('?') { '&' } else { '?' });
    for (idx, (key, value)) in params.iter().enumerate() {
        if idx > 0 {
            out.push('&');
        }
        push_percent_encoded(&mut out, key);
        out.push('=');
        push_percent_encoded(&mut out, value);
    }
    out
}

fn push_percent_encoded(out: &mut String, input: &str) {
    use std::fmt::Write;
    for byte in input.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(*byte as char);
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
}
