use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::{Client, Response, StatusCode, header};
use tokio::sync::Semaphore;

use crate::features::cs2_catalog::catalog::{Cs2Category, Cs2Language};
use crate::infra::config::Cs2Settings;

const MAX_CS2_DATASET_BYTES: usize = 128 * 1024 * 1024;

#[derive(Clone, Copy, Debug)]
pub enum Cs2UpstreamError {
    NotFound,
    CircuitOpen,
    ConcurrencyLimitReached,
    HttpStatus(u16),
    InvalidPayload,
    Transport,
}

pub enum Cs2FetchResult {
    Modified {
        bytes: Vec<u8>,
        etag: Option<String>,
        last_modified: Option<String>,
    },
    NotModified,
}

#[derive(Clone)]
pub struct Cs2CatalogClient {
    http: Client,
    settings: Cs2Settings,
    local_semaphore: Arc<Semaphore>,
    consecutive_failures: Arc<AtomicU32>,
    circuit_open_until_ms: Arc<AtomicU64>,
    jitter_counter: Arc<AtomicU64>,
}

impl Cs2CatalogClient {
    #[must_use]
    pub fn new(http: Client, settings: Cs2Settings) -> Self {
        let local_permits = settings.local_concurrency.max(1);
        Self {
            http,
            settings,
            local_semaphore: Arc::new(Semaphore::new(local_permits)),
            consecutive_failures: Arc::new(AtomicU32::new(0)),
            circuit_open_until_ms: Arc::new(AtomicU64::new(0)),
            jitter_counter: Arc::new(AtomicU64::new(0)),
        }
    }

    #[must_use]
    pub fn settings(&self) -> &Cs2Settings {
        &self.settings
    }

    fn current_epoch_ms() -> u64 {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        u64::try_from(millis).unwrap_or(u64::MAX)
    }

    fn is_circuit_open(&self) -> bool {
        let until = self.circuit_open_until_ms.load(Ordering::Relaxed);
        until > Self::current_epoch_ms()
    }

    fn record_success(&self) {
        self.consecutive_failures.store(0, Ordering::Relaxed);
        self.circuit_open_until_ms.store(0, Ordering::Relaxed);
    }

    fn record_failure(&self) {
        let now = Self::current_epoch_ms();
        let until = self.circuit_open_until_ms.load(Ordering::Relaxed);
        if until > 0 && until <= now {
            self.circuit_open_until_ms.store(0, Ordering::Relaxed);
            self.consecutive_failures.store(0, Ordering::Relaxed);
        }
        let failures = self.consecutive_failures.fetch_add(1, Ordering::Relaxed) + 1;
        if failures >= self.settings.circuit_breaker_threshold {
            let next_until = now.saturating_add(self.settings.circuit_breaker_cooldown_ms);
            self.circuit_open_until_ms
                .store(next_until, Ordering::Relaxed);
        }
    }

    fn compute_retry_delay_ms(&self, attempt: u32) -> u64 {
        let exp = 1u64.checked_shl(attempt).unwrap_or(16);
        let base = self.settings.retry_base_delay_ms.saturating_mul(exp);
        let seq = self.jitter_counter.fetch_add(1, Ordering::Relaxed);
        let jitter_range = (base / 4).max(1);
        let jitter = seq % jitter_range;
        base.saturating_add(jitter)
    }

    fn build_dataset_url(&self, language_code: &str, category: Cs2Category) -> String {
        let base = self.settings.api_base_url.trim_end_matches('/');
        format!("{base}/{language_code}/{}.json", category.as_slug())
    }

    pub async fn fetch_dataset(
        &self,
        language: Cs2Language,
        category: Cs2Category,
        etag: Option<&str>,
        last_modified: Option<&str>,
    ) -> Result<Cs2FetchResult, Cs2UpstreamError> {
        let primary_url = self.build_dataset_url(language.as_code(), category);
        match self
            .fetch_url_with_guards(&primary_url, etag, last_modified)
            .await
        {
            Ok(Some(res)) => Self::decode_response(res).await,
            Ok(None) => {
                let fallback = self.settings.fallback_language.trim();
                let Some(fallback_lang) = Cs2Language::from_code(fallback) else {
                    return Err(Cs2UpstreamError::NotFound);
                };
                if fallback_lang == language {
                    return Err(Cs2UpstreamError::NotFound);
                }
                let fallback_url = self.build_dataset_url(fallback_lang.as_code(), category);
                let Some(fallback_res) = self
                    .fetch_url_with_guards(&fallback_url, None, None)
                    .await?
                else {
                    return Err(Cs2UpstreamError::NotFound);
                };
                Self::decode_response(fallback_res).await
            }
            Err(err) => Err(err),
        }
    }

    async fn decode_response(mut response: Response) -> Result<Cs2FetchResult, Cs2UpstreamError> {
        if response.status() == StatusCode::NOT_MODIFIED {
            return Ok(Cs2FetchResult::NotModified);
        }

        if let Some(len) = response.content_length()
            && len > u64::try_from(MAX_CS2_DATASET_BYTES).unwrap_or(u64::MAX)
        {
            return Err(Cs2UpstreamError::InvalidPayload);
        }

        let etag = response
            .headers()
            .get(header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(ToOwned::to_owned);
        let last_modified = response
            .headers()
            .get(header::LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .map(ToOwned::to_owned);

        let initial_cap = response
            .content_length()
            .and_then(|len| usize::try_from(len).ok())
            .map_or(0, |len| len.min(MAX_CS2_DATASET_BYTES));
        let mut bytes = Vec::with_capacity(initial_cap);

        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| Cs2UpstreamError::Transport)?
        {
            if bytes.len().saturating_add(chunk.len()) > MAX_CS2_DATASET_BYTES {
                return Err(Cs2UpstreamError::InvalidPayload);
            }
            bytes.extend_from_slice(&chunk);
        }

        let trimmed = bytes.trim_ascii();
        if !(trimmed.starts_with(b"{") || trimmed.starts_with(b"[")) {
            return Err(Cs2UpstreamError::InvalidPayload);
        }

        if serde_json::from_slice::<serde::de::IgnoredAny>(trimmed).is_err() {
            return Err(Cs2UpstreamError::InvalidPayload);
        }

        Ok(Cs2FetchResult::Modified {
            bytes: trimmed.to_vec(),
            etag,
            last_modified,
        })
    }

    async fn fetch_url_with_guards(
        &self,
        url: &str,
        etag: Option<&str>,
        last_modified: Option<&str>,
    ) -> Result<Option<Response>, Cs2UpstreamError> {
        if self.is_circuit_open() {
            tracing::warn!(url, "CS2 API circuit open");
            return Err(Cs2UpstreamError::CircuitOpen);
        }

        let _permit = self
            .local_semaphore
            .acquire()
            .await
            .map_err(|_| Cs2UpstreamError::ConcurrencyLimitReached)?;

        self.execute_with_retries(url, etag, last_modified).await
    }

    async fn execute_with_retries(
        &self,
        url: &str,
        etag: Option<&str>,
        last_modified: Option<&str>,
    ) -> Result<Option<Response>, Cs2UpstreamError> {
        let timeout = Duration::from_millis(self.settings.request_timeout_ms);
        let mut attempt = 0u32;

        loop {
            if self.is_circuit_open() {
                return Err(Cs2UpstreamError::CircuitOpen);
            }

            let mut req = self
                .http
                .get(url)
                .header(header::ACCEPT, "application/json")
                .timeout(timeout);

            if let Some(tag) = etag {
                req = req.header(header::IF_NONE_MATCH, tag);
            }
            if let Some(modified) = last_modified {
                req = req.header(header::IF_MODIFIED_SINCE, modified);
            }

            let Ok(response) = req.send().await else {
                if attempt < self.settings.max_retries {
                    let delay_ms = self.compute_retry_delay_ms(attempt);
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                    continue;
                }
                self.record_failure();
                return Err(Cs2UpstreamError::Transport);
            };

            let status = response.status();
            if status.is_success() || status == StatusCode::NOT_MODIFIED {
                self.record_success();
                return Ok(Some(response));
            }

            if status == StatusCode::NOT_FOUND {
                self.record_success();
                return Ok(None);
            }

            let retryable = status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
            if retryable && attempt < self.settings.max_retries {
                let delay_ms = self.compute_retry_delay_ms(attempt);
                attempt += 1;
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                continue;
            }

            if status.is_server_error() {
                self.record_failure();
            }
            return Err(Cs2UpstreamError::HttpStatus(status.as_u16()));
        }
    }
}
