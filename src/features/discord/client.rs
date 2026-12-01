use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::{Client, Response, StatusCode};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::features::discord::dto::{
    DiscordCollectibleEffect, DiscordCollectibleProduct, DiscordCollectibleProductItem,
    DiscordCollectibleStyles,
};
use crate::infra::config::DiscordSettings;
use crate::infra::redis::RedisStore;

const DISCORD_SEMAPHORE_KEY: &str = "semaphore:discord:global";
const MAX_RETRY_AFTER_MS: u64 = 5_000;

const DISCORD_CLIENT_VERSION: &str = "1.0.1208";
const CHROME_VERSION: &str = "148.0.7778.280";
const CHROME_MAJOR_VERSION: &str = "148";
const ELECTRON_VERSION: &str = "42.7.1";
const CLIENT_BUILD_NUMBER: u32 = 584_025;
const NATIVE_BUILD_NUMBER: u32 = 87_135;
const OS_VERSION: &str = "10.0.26100";

#[derive(Clone, Copy, Debug)]
pub enum DiscordUpstreamError {
    NotConfigured,
    CircuitOpen,
    ConcurrencyLimitReached,
    HttpStatus(u16),
    Transport,
}

struct GlobalSlotGuard {
    redis: RedisStore,
    active: bool,
}

impl GlobalSlotGuard {
    async fn release(mut self) {
        if self.active {
            self.active = false;
            self.redis.decr(DISCORD_SEMAPHORE_KEY).await;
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
                redis.decr(DISCORD_SEMAPHORE_KEY).await;
            });
        }
    }
}

#[derive(Clone)]
pub struct DiscordApiClient {
    http: Client,
    redis: RedisStore,
    settings: DiscordSettings,
    local_semaphore: Arc<Semaphore>,
    consecutive_failures: Arc<AtomicU32>,
    circuit_open_until_ms: Arc<AtomicU64>,
    jitter_counter: Arc<AtomicU64>,
}

impl DiscordApiClient {
    pub fn new(http: Client, redis: RedisStore, settings: DiscordSettings) -> Self {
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

    pub fn settings(&self) -> &DiscordSettings {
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
                "Discord API circuit breaker tripped"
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

    async fn fetch_discord_api(
        &self,
        path: &str,
    ) -> Result<Option<Response>, DiscordUpstreamError> {
        let Some(raw_token) = self.settings.selfbot_token.as_deref() else {
            tracing::warn!("DISCORD_SELFBOT_TOKEN is not configured");
            return Err(DiscordUpstreamError::NotConfigured);
        };
        let token = sanitize_selfbot_token(raw_token);
        if token.is_empty() {
            return Err(DiscordUpstreamError::NotConfigured);
        }

        let base = self.settings.api_base_url.trim_end_matches('/');
        let full_url = format!("{base}{path}");
        let sanitized_url = full_url.split('?').next().unwrap_or(&full_url);

        if self.is_circuit_open() {
            tracing::warn!(url = sanitized_url, "Discord API circuit open");
            return Err(DiscordUpstreamError::CircuitOpen);
        }

        let _permit = self
            .local_semaphore
            .acquire()
            .await
            .map_err(|_| DiscordUpstreamError::ConcurrencyLimitReached)?;

        let global_count = self
            .redis
            .incr_with_ttl(DISCORD_SEMAPHORE_KEY, self.settings.semaphore_ttl_secs)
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
                "Global Discord slot limit reached"
            );
            guard.release().await;
            return Err(DiscordUpstreamError::ConcurrencyLimitReached);
        }

        let result = self
            .execute_with_retries(&full_url, sanitized_url, &token)
            .await;
        guard.release().await;
        result
    }

    async fn execute_with_retries(
        &self,
        full_url: &str,
        sanitized_url: &str,
        token: &str,
    ) -> Result<Option<Response>, DiscordUpstreamError> {
        let mut attempt = 0u32;

        loop {
            if self.is_circuit_open() {
                return Err(DiscordUpstreamError::CircuitOpen);
            }

            let headers = build_selfbot_headers(token);
            match self
                .http
                .get(full_url)
                .timeout(Duration::from_millis(self.settings.request_timeout_ms))
                .headers(headers)
                .send()
                .await
            {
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
                            .and_then(|val| val.to_str().ok());
                        let delay_ms = self.compute_retry_delay_ms(attempt, retry_after);
                        attempt += 1;
                        tracing::warn!(
                            status = status.as_u16(),
                            attempt,
                            delay_ms,
                            url = sanitized_url,
                            "Retrying Discord API request"
                        );
                        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                        continue;
                    }

                    if should_trip_circuit(status) {
                        self.record_failure(sanitized_url, Some(status.as_u16()));
                    }
                    tracing::warn!(
                        status = status.as_u16(),
                        url = sanitized_url,
                        "Discord API request failed"
                    );
                    return Err(DiscordUpstreamError::HttpStatus(status.as_u16()));
                }
                Err(err) => {
                    let sanitized_err = err.without_url();
                    if attempt < self.settings.max_retries {
                        let delay_ms = self.compute_retry_delay_ms(attempt, None);
                        attempt += 1;
                        tracing::warn!(
                            error = %sanitized_err,
                            attempt,
                            delay_ms,
                            url = sanitized_url,
                            "Retrying Discord API transport error"
                        );
                        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                        continue;
                    }

                    self.record_failure(sanitized_url, None);
                    tracing::warn!(
                        error = %sanitized_err,
                        url = sanitized_url,
                        "Discord API transport failure"
                    );
                    return Err(DiscordUpstreamError::Transport);
                }
            }
        }
    }

    pub async fn fetch_user_profile(
        &self,
        user_id: &str,
    ) -> Result<Option<RawDiscordUserProfileResponse>, DiscordUpstreamError> {
        let path = format!(
            "/users/{user_id}/profile?type=sidebar&with_mutual_guilds=true&with_mutual_friends=true&with_mutual_friends_count=true"
        );
        let Some(response) = self.fetch_discord_api(&path).await? else {
            return Ok(None);
        };

        let parsed: RawDiscordUserProfileResponse = response
            .json()
            .await
            .map_err(|_| DiscordUpstreamError::Transport)?;
        Ok(Some(parsed))
    }

    pub async fn fetch_collectible_product(
        &self,
        sku_id: &str,
    ) -> Option<DiscordCollectibleProduct> {
        if !crate::features::discord::snowflake::is_safe_asset_segment(sku_id) {
            return None;
        }
        let path = format!("/collectibles-products/{sku_id}");
        let response = self.fetch_discord_api(&path).await.ok()??;
        let raw: RawCollectibleProductResponse = match response.json().await {
            Ok(parsed) => parsed,
            Err(err) => {
                tracing::warn!(error = %err.without_url(), sku_id, "Discord collectible JSON parse failed");
                return None;
            }
        };

        let items = raw
            .items
            .unwrap_or_default()
            .into_iter()
            .map(|item| DiscordCollectibleProductItem {
                kind: item.kind,
                sku_id: item.sku_id,
                title: item.title,
                description: item.description,
                accessibility_label: item.accessibility_label,
                animation_type: item.animation_type,
                static_frame_src: item.static_frame_src,
                thumbnail_preview_src: item.thumbnail_preview_src,
                reduced_motion_src: item.reduced_motion_src,
                effects: item.effects,
            })
            .collect();

        Some(DiscordCollectibleProduct {
            sku_id: raw.sku_id,
            name: raw.name,
            summary: raw.summary,
            store_listing_id: raw.store_listing_id,
            styles: raw.styles.map(|styles| DiscordCollectibleStyles {
                background_colors: styles.background,
                button_colors: styles.button,
                confetti_colors: styles.confetti,
            }),
            items,
            kind: raw.kind,
            category_sku_id: raw.category_sku_id,
        })
    }
}

fn should_trip_circuit(status: StatusCode) -> bool {
    status.is_server_error()
        || status == StatusCode::TOO_MANY_REQUESTS
        || status == StatusCode::UNAUTHORIZED
        || status == StatusCode::FORBIDDEN
}

pub fn sanitize_selfbot_token(raw: &str) -> String {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("bearer ") {
        trimmed[7..].trim().to_owned()
    } else if lower.starts_with("bot ") {
        trimmed[4..].trim().to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[derive(Serialize)]
struct SuperProperties<'a> {
    os: &'static str,
    browser: &'static str,
    release_channel: &'static str,
    client_version: &'static str,
    os_version: &'static str,
    os_arch: &'static str,
    app_arch: &'static str,
    system_locale: &'static str,
    has_client_mods: bool,
    client_launch_id: String,
    browser_user_agent: &'a str,
    browser_version: &'static str,
    os_sdk_version: &'static str,
    client_build_number: u32,
    native_build_number: u32,
    client_event_source: Option<&'static str>,
    launch_signature: String,
    client_heartbeat_session_id: String,
    client_app_state: &'static str,
}

fn build_super_properties(user_agent: &str) -> String {
    let props = SuperProperties {
        os: "Windows",
        browser: "Discord Client",
        release_channel: "ptb",
        client_version: DISCORD_CLIENT_VERSION,
        os_version: OS_VERSION,
        os_arch: "x64",
        app_arch: "x64",
        system_locale: "en-US",
        has_client_mods: false,
        client_launch_id: Uuid::new_v4().to_string(),
        browser_user_agent: user_agent,
        browser_version: ELECTRON_VERSION,
        os_sdk_version: OS_VERSION,
        client_build_number: CLIENT_BUILD_NUMBER,
        native_build_number: NATIVE_BUILD_NUMBER,
        client_event_source: None,
        launch_signature: Uuid::new_v4().to_string(),
        client_heartbeat_session_id: Uuid::new_v4().to_string(),
        client_app_state: "focused",
    };

    let json = sonic_rs::to_string(&props).unwrap_or_default();
    encode_base64(json.as_bytes())
}

fn build_selfbot_headers(token: &str) -> HeaderMap {
    let user_agent = format!(
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) discord/{DISCORD_CLIENT_VERSION} Chrome/{CHROME_VERSION} Electron/{ELECTRON_VERSION} Safari/537.36"
    );
    let sec_ch_ua = format!("\"Not/A)Brand\";v=\"99\", \"Chromium\";v=\"{CHROME_MAJOR_VERSION}\"");
    let super_props = build_super_properties(&user_agent);

    let mut headers = HeaderMap::new();
    let pairs = [
        ("accept", "*/*"),
        ("accept-language", "en-US,zh-Hans-CN;q=0.9"),
        ("authorization", token),
        ("priority", "u=1, i"),
        ("referer", "https://ptb.discord.com/channels/@me"),
        ("sec-ch-ua", sec_ch_ua.as_str()),
        ("sec-ch-ua-mobile", "?0"),
        ("sec-ch-ua-platform", "\"Windows\""),
        ("sec-fetch-dest", "empty"),
        ("sec-fetch-mode", "cors"),
        ("sec-fetch-site", "same-origin"),
        ("user-agent", user_agent.as_str()),
        ("x-debug-options", "bugReporterEnabled"),
        ("x-discord-locale", "en-US"),
        ("x-discord-timezone", "Asia/Saigon"),
        ("x-super-properties", super_props.as_str()),
    ];

    for (name, value) in pairs {
        if let (Ok(header_name), Ok(header_val)) = (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_str(value),
        ) {
            headers.insert(header_name, header_val);
        }
    }

    headers
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(char::from(TABLE[((triple >> 18) & 0x3f) as usize]));
        out.push(char::from(TABLE[((triple >> 12) & 0x3f) as usize]));
        out.push(if chunk.len() > 1 {
            char::from(TABLE[((triple >> 6) & 0x3f) as usize])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(TABLE[(triple & 0x3f) as usize])
        } else {
            '='
        });
    }
    out
}

#[derive(Deserialize)]
pub struct RawDiscordUserProfileResponse {
    pub user: RawDiscordUser,
    pub status: Option<String>,
    pub user_status: Option<String>,
    pub client_status: Option<RawDiscordClientStatus>,
    pub activities: Option<Vec<RawDiscordActivity>>,
    pub premium_type: Option<u32>,
    pub premium_since: Option<String>,
    pub premium_guild_since: Option<String>,
    pub user_profile: Option<RawDiscordUserProfile>,
    pub badges: Option<Vec<RawDiscordBadge>>,
    pub legacy_username: Option<String>,
}

#[derive(Deserialize)]
pub struct RawDiscordUser {
    pub id: String,
    pub username: String,
    pub global_name: Option<String>,
    pub avatar: Option<String>,
    pub avatar_decoration_data: Option<RawAvatarDecorationData>,
    pub collectibles: Option<RawUserCollectibles>,
    pub discriminator: String,
    pub public_flags: Option<u64>,
    pub primary_guild: Option<RawDiscordClan>,
    pub clan: Option<RawDiscordClan>,
    pub flags: Option<u64>,
    pub banner: Option<String>,
    pub banner_color: Option<String>,
    pub accent_color: Option<u32>,
    pub bio: Option<String>,
}

#[derive(Deserialize)]
pub struct RawAvatarDecorationData {
    pub asset: Option<String>,
    pub sku_id: Option<String>,
    pub expires_at: Option<String>,
}

#[derive(Deserialize)]
pub struct RawUserCollectibles {
    pub nameplate: Option<RawUserNameplate>,
}

#[derive(Deserialize)]
pub struct RawUserNameplate {
    pub asset: String,
    pub palette: String,
    pub label: String,
    pub sku_id: String,
    pub expires_at: Option<String>,
}

#[derive(Deserialize)]
pub struct RawDiscordClan {
    pub identity_guild_id: String,
    pub identity_enabled: bool,
    pub tag: String,
    pub badge: String,
}

#[derive(Deserialize)]
pub struct RawDiscordUserProfile {
    pub bio: Option<String>,
    pub accent_color: Option<u32>,
    pub pronouns: Option<String>,
    pub profile_effect: Option<RawProfileEffect>,
    pub collectibles: Option<Vec<RawProfileCollectibleItem>>,
}

#[derive(Deserialize)]
pub struct RawProfileEffect {
    pub sku_id: String,
    pub expires_at: Option<String>,
}

#[derive(Deserialize)]
pub struct RawProfileCollectibleItem {
    pub sku_id: String,
    #[serde(rename = "type")]
    pub kind: u32,
    pub expires_at: Option<String>,
}

#[derive(Deserialize)]
pub struct RawDiscordBadge {
    pub id: String,
    pub description: String,
    pub icon: String,
}

#[derive(Deserialize)]
pub struct RawDiscordClientStatus {
    pub desktop: Option<String>,
    pub mobile: Option<String>,
    pub web: Option<String>,
    pub embedded: Option<String>,
}

#[derive(Deserialize)]
pub struct RawDiscordActivity {
    pub id: Option<String>,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: u8,
    pub state: Option<String>,
    pub details: Option<String>,
    pub created_at: Option<u64>,
    pub timestamps: Option<RawActivityTimestamps>,
    pub assets: Option<RawActivityAssets>,
    pub emoji: Option<RawActivityEmoji>,
}

#[derive(Deserialize)]
pub struct RawActivityTimestamps {
    pub start: Option<u64>,
    pub end: Option<u64>,
}

#[derive(Deserialize)]
pub struct RawActivityAssets {
    pub large_image: Option<String>,
    pub large_text: Option<String>,
    pub small_image: Option<String>,
    pub small_text: Option<String>,
}

#[derive(Deserialize)]
pub struct RawActivityEmoji {
    pub id: Option<String>,
    pub name: Option<String>,
    pub animated: Option<bool>,
}

#[derive(Deserialize)]
struct RawCollectibleProductResponse {
    sku_id: String,
    name: Option<String>,
    summary: Option<String>,
    store_listing_id: Option<String>,
    styles: Option<RawCollectibleStyles>,
    items: Option<Vec<RawCollectibleItem>>,
    #[serde(rename = "type")]
    kind: Option<u32>,
    category_sku_id: Option<String>,
}

#[derive(Deserialize)]
struct RawCollectibleStyles {
    #[serde(rename = "background_colors")]
    background: Option<Vec<u32>>,
    #[serde(rename = "button_colors")]
    button: Option<Vec<u32>>,
    #[serde(rename = "confetti_colors")]
    confetti: Option<Vec<u32>>,
}

#[derive(Deserialize)]
struct RawCollectibleItem {
    #[serde(rename = "type")]
    kind: u32,
    sku_id: String,
    title: Option<String>,
    description: Option<String>,
    #[serde(rename = "accessibilityLabel")]
    accessibility_label: Option<String>,
    #[serde(rename = "animationType")]
    animation_type: Option<u32>,
    #[serde(rename = "staticFrameSrc")]
    static_frame_src: Option<String>,
    #[serde(rename = "thumbnailPreviewSrc")]
    thumbnail_preview_src: Option<String>,
    #[serde(rename = "reducedMotionSrc")]
    reduced_motion_src: Option<String>,
    effects: Option<Vec<DiscordCollectibleEffect>>,
}
