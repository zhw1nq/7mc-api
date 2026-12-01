use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::{Client, StatusCode, header};
use serde::de::DeserializeOwned;
use tokio::sync::Semaphore;

use crate::infra::config::VipcoreSettings;

const MAX_VIPCORE_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VipcoreUpstreamError {
    NotFound,
    CircuitOpen,
    ConcurrencyLimitReached,
    HttpStatus(u16),
    InvalidPayload,
    Transport,
}

#[derive(Clone)]
pub struct VipcoreClient {
    http: Client,
    settings: VipcoreSettings,
    local_semaphore: Arc<Semaphore>,
    consecutive_failures: Arc<AtomicU32>,
    circuit_open_until_ms: Arc<AtomicU64>,
    jitter_counter: Arc<AtomicU64>,
}

impl VipcoreClient {
    #[must_use]
    pub fn new(http: Client, settings: VipcoreSettings) -> Self {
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

    fn build_asset_url(&self, file_name: &str) -> String {
        let base = self.settings.cdn_base_url.trim_end_matches('/');
        let clean = file_name.trim_start_matches('/');
        format!("{base}/{clean}")
    }

    pub async fn fetch_jsonc<T: DeserializeOwned>(
        &self,
        file_name: &str,
    ) -> Result<T, VipcoreUpstreamError> {
        let url = self.build_asset_url(file_name);
        let raw_text = self.fetch_text_with_guards(&url).await?;
        parse_jsonc(&raw_text)
    }

    async fn fetch_text_with_guards(&self, url: &str) -> Result<String, VipcoreUpstreamError> {
        if self.is_circuit_open() {
            tracing::warn!(url, "VIPCore CDN circuit open");
            return Err(VipcoreUpstreamError::CircuitOpen);
        }

        let _permit = self
            .local_semaphore
            .acquire()
            .await
            .map_err(|_| VipcoreUpstreamError::ConcurrencyLimitReached)?;

        let timeout = Duration::from_millis(self.settings.request_timeout_ms);
        let mut attempt = 0u32;

        loop {
            if self.is_circuit_open() {
                return Err(VipcoreUpstreamError::CircuitOpen);
            }

            let req = self
                .http
                .get(url)
                .header(header::ACCEPT, "application/json")
                .header(header::CACHE_CONTROL, "no-store")
                .timeout(timeout);

            let Ok(response) = req.send().await else {
                if attempt < self.settings.max_retries {
                    let delay_ms = self.compute_retry_delay_ms(attempt);
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                    continue;
                }
                self.record_failure();
                return Err(VipcoreUpstreamError::Transport);
            };

            let status = response.status();
            if status.is_success() {
                self.record_success();
                return read_bounded_utf8(response, MAX_VIPCORE_PAYLOAD_BYTES).await;
            }

            if status == StatusCode::NOT_FOUND {
                self.record_success();
                return Err(VipcoreUpstreamError::NotFound);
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
            return Err(VipcoreUpstreamError::HttpStatus(status.as_u16()));
        }
    }
}

pub fn parse_jsonc<T: DeserializeOwned>(raw: &str) -> Result<T, VipcoreUpstreamError> {
    if let Ok(parsed) = sonic_rs::from_str(raw) {
        return Ok(parsed);
    }

    let cleaned = strip_jsonc(raw);
    sonic_rs::from_str(&cleaned).map_err(|_| VipcoreUpstreamError::InvalidPayload)
}

async fn read_bounded_utf8(
    mut response: reqwest::Response,
    max_bytes: usize,
) -> Result<String, VipcoreUpstreamError> {
    if let Some(len) = response.content_length()
        && len > u64::try_from(max_bytes).unwrap_or(u64::MAX)
    {
        return Err(VipcoreUpstreamError::InvalidPayload);
    }

    let initial_cap = response
        .content_length()
        .and_then(|len| usize::try_from(len).ok())
        .map_or(0, |len| len.min(max_bytes));
    let mut bytes = Vec::with_capacity(initial_cap);

    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| VipcoreUpstreamError::Transport)?
    {
        if bytes.len().saturating_add(chunk.len()) > max_bytes {
            return Err(VipcoreUpstreamError::InvalidPayload);
        }
        bytes.extend_from_slice(&chunk);
    }

    String::from_utf8(bytes).map_err(|_| VipcoreUpstreamError::InvalidPayload)
}

pub fn strip_jsonc(raw: &str) -> String {
    let without_comments = strip_comments(raw);
    strip_trailing_commas(&without_comments)
}

fn strip_comments(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    while i < len {
        let ch = raw[i..].chars().next().unwrap_or('\0');
        let ch_len = ch.len_utf8();

        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            i += ch_len;
            continue;
        }

        if ch == '"' {
            in_string = true;
            out.push(ch);
            i += ch_len;
            continue;
        }

        if ch == '/' && i + 1 < len {
            let next = bytes[i + 1];
            if next == b'/' {
                i += 2;
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            if next == b'*' {
                i += 2;
                while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    if bytes[i] == b'\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
                i = (i + 2).min(len);
                continue;
            }
        }

        out.push(ch);
        i += ch_len;
    }

    out
}

fn strip_trailing_commas(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    while i < len {
        let ch = input[i..].chars().next().unwrap_or('\0');
        let ch_len = ch.len_utf8();

        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            i += ch_len;
            continue;
        }

        if ch == '"' {
            in_string = true;
            out.push(ch);
            i += ch_len;
            continue;
        }

        if ch == ',' {
            let mut lookahead = i + 1;
            while lookahead < len && bytes[lookahead].is_ascii_whitespace() {
                lookahead += 1;
            }
            if lookahead < len && (bytes[lookahead] == b'}' || bytes[lookahead] == b']') {
                i += 1;
                continue;
            }
        }

        out.push(ch);
        i += ch_len;
    }

    out
}

#[cfg(test)]
mod tests {
    use super::parse_jsonc;
    use crate::features::vipcore::dto::VipcoreModelsData;

    #[test]
    fn parses_plain_json_directly() {
        let raw = r#"{"version":"4.3","categories":{"Private":{"Ellen Joe":{"id":"ellen_joe","model":"characters/models/ellen_joe.vmdl"}}}}"#;
        let parsed: VipcoreModelsData = parse_jsonc(raw).expect("plain JSON should parse");
        assert_eq!(parsed.version, "4.3");
        assert_eq!(parsed.categories["Private"]["Ellen Joe"].id, "ellen_joe");
    }

    #[test]
    fn strips_comments_and_trailing_commas_safely() {
        let raw = r#"
        {
          // line comment before version
          "version": "4.3",
          /* block
             comment */
          "categories": {
            "CDN Links // literal /* untouched */": {
              "Sample // Model": {
                "id": "sample_model",
                "model": "https://cdn.vhming.com/uploader/vipcore/models/test.vmdl",
              },
            },
          },
        }
        "#;

        let parsed: VipcoreModelsData = parse_jsonc(raw).expect("JSONC should parse");
        let group = &parsed.categories["CDN Links // literal /* untouched */"];
        let item = &group["Sample // Model"];
        assert_eq!(item.id, "sample_model");
        assert_eq!(
            item.model,
            "https://cdn.vhming.com/uploader/vipcore/models/test.vmdl"
        );
    }
}
