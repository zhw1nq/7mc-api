use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use reqwest::{Client, Response, StatusCode};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;

use crate::features::faceit::identifier::percent_encode_segment;
use crate::infra::config::FaceitSettings;
use crate::infra::redis::RedisStore;

const FACEIT_SEMAPHORE_KEY: &str = "semaphore:faceit:global";
const MAX_RETRY_AFTER_MS: u64 = 5_000;

#[derive(Clone, Copy, Debug)]
pub enum FaceitUpstreamError {
    NotConfigured,
    CircuitOpen,
    ConcurrencyLimitReached,
    HttpStatus(u16),
    Transport,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RawFaceitGameDetail {
    pub region: Option<String>,
    pub game_player_id: Option<String>,
    pub skill_level: Option<u32>,
    pub faceit_elo: Option<u32>,
    pub game_player_name: Option<String>,
    pub skill_level_label: Option<String>,
    pub game_profile_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RawFaceitInfractions {
    pub last_infraction_date: Option<String>,
    pub afk: Option<u32>,
    pub leaver: Option<u32>,
    pub qm_not_checkedin: Option<u32>,
    pub qm_not_voted: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RawFaceitPlayerResponse {
    pub player_id: String,
    pub nickname: String,
    pub avatar: Option<String>,
    pub country: Option<String>,
    pub cover_image: Option<String>,
    pub cover_featured_image: Option<String>,
    pub games: Option<HashMap<String, RawFaceitGameDetail>>,
    pub steam_id_64: Option<String>,
    pub steam_nickname: Option<String>,
    pub memberships: Option<Vec<String>>,
    pub faceit_url: Option<String>,
    pub membership_type: Option<String>,
    pub status: Option<String>,
    pub activated_at: Option<String>,
    pub verified: Option<bool>,
    pub infractions: Option<RawFaceitInfractions>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RawFaceitStatsSegment {
    pub stats: Option<HashMap<String, serde_json::Value>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RawFaceitCs2StatsResponse {
    pub lifetime: Option<HashMap<String, serde_json::Value>>,
    pub segments: Option<Vec<RawFaceitStatsSegment>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RawFaceitBanItem {
    pub reason: Option<String>,
    pub starts_at: Option<String>,
    pub ends_at: Option<String>,
    #[serde(rename = "type")]
    pub ban_type: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RawFaceitBansResponse {
    pub items: Option<Vec<RawFaceitBanItem>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RawFaceitMatchHistoryItem {
    pub match_id: String,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RawFaceitMatchHistoryResponse {
    pub items: Option<Vec<RawFaceitMatchHistoryItem>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RawFaceitPlayerRankingResponse {
    pub position: Option<u64>,
    pub global_position: Option<u64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RawFaceitMatchPlayerStats {
    pub player_id: Option<String>,
    pub player_stats: Option<HashMap<String, serde_json::Value>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RawFaceitMatchTeam {
    pub team_stats: Option<HashMap<String, serde_json::Value>>,
    pub players: Option<Vec<RawFaceitMatchPlayerStats>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RawFaceitMatchRound {
    pub map: Option<String>,
    pub round_stats: Option<HashMap<String, serde_json::Value>>,
    pub teams: Option<Vec<RawFaceitMatchTeam>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RawFaceitMatchStatsResponse {
    pub rounds: Option<Vec<RawFaceitMatchRound>>,
}

struct GlobalSlotGuard {
    redis: RedisStore,
    active: bool,
}

impl GlobalSlotGuard {
    async fn release(mut self) {
        if self.active {
            self.active = false;
            self.redis.decr(FACEIT_SEMAPHORE_KEY).await;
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
                redis.decr(FACEIT_SEMAPHORE_KEY).await;
            });
        }
    }
}

#[derive(Clone)]
pub struct FaceitApiClient {
    http: Client,
    redis: RedisStore,
    settings: FaceitSettings,
    local_semaphore: Arc<Semaphore>,
    consecutive_failures: Arc<AtomicU32>,
    circuit_open_until_ms: Arc<AtomicU64>,
    jitter_counter: Arc<AtomicU64>,
}

impl FaceitApiClient {
    pub fn new(http: Client, redis: RedisStore, settings: FaceitSettings) -> Self {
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

    pub fn settings(&self) -> &FaceitSettings {
        &self.settings
    }

    fn require_api_key(&self) -> Result<&str, FaceitUpstreamError> {
        self.settings
            .api_key
            .as_deref()
            .filter(|k| !k.is_empty())
            .ok_or(FaceitUpstreamError::NotConfigured)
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
                "FACEIT API circuit breaker tripped"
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

    async fn fetch_faceit_api(
        &self,
        path: &str,
        params: &[(&str, &str)],
    ) -> Result<Option<Response>, FaceitUpstreamError> {
        let api_key = self.require_api_key()?;
        let base = self.settings.api_base_url.trim_end_matches('/');
        let full_url = format!("{base}{path}");

        if self.is_circuit_open() {
            tracing::warn!(url = %full_url, "FACEIT API circuit open");
            return Err(FaceitUpstreamError::CircuitOpen);
        }

        let _permit = self
            .local_semaphore
            .acquire()
            .await
            .map_err(|_| FaceitUpstreamError::ConcurrencyLimitReached)?;

        let global_count = self
            .redis
            .incr_with_ttl(FACEIT_SEMAPHORE_KEY, self.settings.semaphore_ttl_secs)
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
                "Global FACEIT slot limit reached"
            );
            guard.release().await;
            return Err(FaceitUpstreamError::ConcurrencyLimitReached);
        }

        let result = self.execute_with_retries(&full_url, params, api_key).await;
        guard.release().await;
        result
    }

    async fn execute_with_retries(
        &self,
        url: &str,
        params: &[(&str, &str)],
        api_key: &str,
    ) -> Result<Option<Response>, FaceitUpstreamError> {
        let request_url = build_url_with_params(url, params);
        let timeout = Duration::from_millis(self.settings.request_timeout_ms);
        let mut attempt = 0u32;

        loop {
            if self.is_circuit_open() {
                return Err(FaceitUpstreamError::CircuitOpen);
            }

            let req = self
                .http
                .get(&request_url)
                .bearer_auth(api_key)
                .header(reqwest::header::ACCEPT, "application/json")
                .timeout(timeout);

            match req.send().await {
                Ok(response) => {
                    let status = response.status();
                    if status.is_success() {
                        self.record_success();
                        return Ok(Some(response));
                    }

                    if status == StatusCode::NOT_FOUND {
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
                            "FACEIT API transient error, retrying"
                        );
                        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                        continue;
                    }

                    self.record_failure(url, Some(status.as_u16()));
                    return Err(FaceitUpstreamError::HttpStatus(status.as_u16()));
                }
                Err(err) => {
                    if attempt < self.settings.max_retries {
                        let delay_ms = self.compute_retry_delay_ms(attempt, None);
                        attempt += 1;
                        tracing::warn!(
                            error = %err,
                            attempt,
                            delay_ms,
                            url,
                            "FACEIT API transport error, retrying"
                        );
                        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                        continue;
                    }
                    self.record_failure(url, None);
                    return Err(FaceitUpstreamError::Transport);
                }
            }
        }
    }

    pub async fn get_player_by_id(
        &self,
        player_id: &str,
    ) -> Result<Option<RawFaceitPlayerResponse>, FaceitUpstreamError> {
        let encoded = percent_encode_segment(player_id);
        let path = format!("/players/{encoded}");
        let Some(res) = self.fetch_faceit_api(&path, &[]).await? else {
            return Ok(None);
        };
        res.json::<RawFaceitPlayerResponse>()
            .await
            .map(Some)
            .map_err(|_| FaceitUpstreamError::Transport)
    }

    pub async fn get_player_by_nickname(
        &self,
        nickname: &str,
    ) -> Result<Option<RawFaceitPlayerResponse>, FaceitUpstreamError> {
        let Some(res) = self
            .fetch_faceit_api("/players", &[("nickname", nickname)])
            .await?
        else {
            return Ok(None);
        };
        res.json::<RawFaceitPlayerResponse>()
            .await
            .map(Some)
            .map_err(|_| FaceitUpstreamError::Transport)
    }

    pub async fn get_player_by_steam_id(
        &self,
        steam_id64: &str,
    ) -> Result<Option<RawFaceitPlayerResponse>, FaceitUpstreamError> {
        let Some(res) = self
            .fetch_faceit_api(
                "/players",
                &[("game", "cs2"), ("game_player_id", steam_id64)],
            )
            .await?
        else {
            return Ok(None);
        };
        res.json::<RawFaceitPlayerResponse>()
            .await
            .map(Some)
            .map_err(|_| FaceitUpstreamError::Transport)
    }

    pub async fn get_player_cs2_stats(
        &self,
        player_id: &str,
    ) -> Result<Option<RawFaceitCs2StatsResponse>, FaceitUpstreamError> {
        let encoded = percent_encode_segment(player_id);
        let path = format!("/players/{encoded}/stats/cs2");
        let Some(res) = self.fetch_faceit_api(&path, &[]).await? else {
            return Ok(None);
        };
        res.json::<RawFaceitCs2StatsResponse>()
            .await
            .map(Some)
            .map_err(|_| FaceitUpstreamError::Transport)
    }

    pub async fn get_player_bans(
        &self,
        player_id: &str,
    ) -> Result<Option<RawFaceitBansResponse>, FaceitUpstreamError> {
        let encoded = percent_encode_segment(player_id);
        let path = format!("/players/{encoded}/bans");
        let Some(res) = self.fetch_faceit_api(&path, &[]).await? else {
            return Ok(None);
        };
        res.json::<RawFaceitBansResponse>()
            .await
            .map(Some)
            .map_err(|_| FaceitUpstreamError::Transport)
    }

    pub async fn get_player_match_history(
        &self,
        player_id: &str,
        limit: usize,
    ) -> Result<Option<RawFaceitMatchHistoryResponse>, FaceitUpstreamError> {
        let encoded = percent_encode_segment(player_id);
        let path = format!("/players/{encoded}/history");
        let limit_str = limit.to_string();
        let Some(res) = self
            .fetch_faceit_api(&path, &[("game", "cs2"), ("limit", &limit_str)])
            .await?
        else {
            return Ok(None);
        };
        res.json::<RawFaceitMatchHistoryResponse>()
            .await
            .map(Some)
            .map_err(|_| FaceitUpstreamError::Transport)
    }

    pub async fn get_player_ranking(
        &self,
        player_id: &str,
        region: &str,
        country: Option<&str>,
    ) -> Option<RawFaceitPlayerRankingResponse> {
        let encoded_region = percent_encode_segment(region);
        let encoded_player = percent_encode_segment(player_id);
        let path = format!("/rankings/games/cs2/regions/{encoded_region}/players/{encoded_player}");
        let mut params = Vec::new();
        let country_lower = country.map(str::to_ascii_lowercase);
        if let Some(ref code) = country_lower {
            params.push(("country", code.as_str()));
        }
        let Ok(Some(res)) = self.fetch_faceit_api(&path, &params).await else {
            return None;
        };
        res.json::<RawFaceitPlayerRankingResponse>().await.ok()
    }

    pub async fn get_match_stats(&self, match_id: &str) -> Option<RawFaceitMatchStatsResponse> {
        let encoded = percent_encode_segment(match_id);
        let path = format!("/matches/{encoded}/stats");
        let Ok(Some(res)) = self.fetch_faceit_api(&path, &[]).await else {
            return None;
        };
        res.json::<RawFaceitMatchStatsResponse>().await.ok()
    }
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
        out.push_str(&percent_encode_segment(key));
        out.push('=');
        out.push_str(&percent_encode_segment(value));
    }
    out
}
