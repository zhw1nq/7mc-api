use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use chrono::{SecondsFormat, Utc};
use moka::future::Cache;
use reqwest::Client;
use serde_json::Value;
use tokio::sync::{Mutex, RwLock, Semaphore};
use tokio::task::JoinSet;

use crate::features::cs2_catalog::catalog::{Cs2Category, Cs2Language, Cs2LanguageInfo};
use crate::features::cs2_catalog::client::{Cs2CatalogClient, Cs2FetchResult, Cs2UpstreamError};
use crate::features::cs2_catalog::dto::{
    Cs2LanguageStatus, Cs2LanguagesResponse, Cs2PurgeResponse, Cs2StatusResponse, Cs2SyncFailure,
    Cs2SyncJobStatus,
};
use crate::features::cs2_catalog::storage::{Cs2DatasetMeta, Cs2DiskStorage};
use crate::infra::cache_config::Cs2CacheConfig;
use crate::infra::config::Cs2Settings;
use crate::infra::redis::RedisStore;

const CS2_META_PREFIX: &str = "cs2:meta:";
const CS2_ITEM_PREFIX: &str = "cs2:item:";
const CS2_SYNC_STATE_KEY: &str = "cs2:sync:state";
const MAX_TRACKED_SYNC_FAILURES: usize = 100;
const SYNC_PROGRESS_FLUSH_INTERVAL: usize = 10;

#[derive(Clone, Copy, Debug)]
pub enum Cs2ServiceError {
    NotFound,
    CircuitOpen,
    RateLimited,
    UpstreamHttp(u16),
    Transport,
    StorageFailure,
}

impl From<Cs2UpstreamError> for Cs2ServiceError {
    fn from(value: Cs2UpstreamError) -> Self {
        match value {
            Cs2UpstreamError::NotFound => Self::NotFound,
            Cs2UpstreamError::CircuitOpen => Self::CircuitOpen,
            Cs2UpstreamError::ConcurrencyLimitReached => Self::RateLimited,
            Cs2UpstreamError::HttpStatus(code) => Self::UpstreamHttp(code),
            Cs2UpstreamError::InvalidPayload | Cs2UpstreamError::Transport => Self::Transport,
        }
    }
}

#[derive(Clone, Copy)]
enum SyncOutcome {
    Updated,
    NotModified,
}

#[derive(Clone)]
pub struct Cs2CatalogService {
    client: Cs2CatalogClient,
    storage: Cs2DiskStorage,
    redis: RedisStore,
    cache: Cs2CacheConfig,
    item_cache: Cache<String, Arc<Value>>,
    dataset_locks: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
    sync_job: Arc<RwLock<Option<Cs2SyncJobStatus>>>,
    cache_generation: Arc<AtomicU64>,
}

impl Cs2CatalogService {
    #[must_use]
    pub fn new(
        http: Client,
        redis: RedisStore,
        settings: Cs2Settings,
        cache: Cs2CacheConfig,
        l1_item_capacity: u64,
        l1_ttl_secs: u64,
    ) -> Self {
        let storage = Cs2DiskStorage::new(&settings.data_dir);
        let client = Cs2CatalogClient::new(http, settings);
        let item_l1_ttl = cache.item_ttl_secs.min(l1_ttl_secs).max(1);
        let item_cache = Cache::builder()
            .max_capacity(l1_item_capacity.max(1))
            .time_to_live(Duration::from_secs(item_l1_ttl))
            .build();

        Self {
            client,
            storage,
            redis,
            cache,
            item_cache,
            dataset_locks: Arc::new(Mutex::new(HashMap::new())),
            sync_job: Arc::new(RwLock::new(None)),
            cache_generation: Arc::new(AtomicU64::new(0)),
        }
    }

    #[must_use]
    pub fn get_supported_languages(&self) -> Cs2LanguagesResponse {
        let languages: Vec<Cs2LanguageInfo> = Cs2Language::ALL
            .into_iter()
            .map(Cs2Language::metadata)
            .collect();
        Cs2LanguagesResponse {
            total: languages.len(),
            languages,
        }
    }

    fn meta_key(language: Cs2Language, category: Cs2Category) -> String {
        format!(
            "{CS2_META_PREFIX}{}:{}",
            language.as_code(),
            category.as_slug()
        )
    }

    fn item_key(language: Cs2Language, id: &str) -> String {
        format!("{CS2_ITEM_PREFIX}{}:{id}", language.as_code())
    }

    fn now_iso() -> String {
        Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
    }

    async fn acquire_dataset_lock(&self, key: &str) -> Arc<Mutex<()>> {
        let mut guard = self.dataset_locks.lock().await;
        Arc::clone(
            guard
                .entry(key.to_owned())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    }

    pub async fn get_category_raw_bytes(
        &self,
        language: Cs2Language,
        category: Cs2Category,
        force_refresh: bool,
    ) -> Result<Vec<u8>, Cs2ServiceError> {
        let meta_key = Self::meta_key(language, category);
        if !force_refresh
            && self
                .redis
                .get_json::<Cs2DatasetMeta>(&meta_key)
                .await
                .is_some()
            && let Some(bytes) = self.storage.read_raw(language, category).await
        {
            return Ok(bytes);
        }

        let lock = self.acquire_dataset_lock(&meta_key).await;
        let _lock_guard = lock.lock().await;

        if !force_refresh
            && self
                .redis
                .get_json::<Cs2DatasetMeta>(&meta_key)
                .await
                .is_some()
            && let Some(bytes) = self.storage.read_raw(language, category).await
        {
            return Ok(bytes);
        }

        let (bytes, _) = self
            .fetch_and_persist_dataset(language, category, force_refresh, true)
            .await?;
        Ok(bytes.unwrap_or_default())
    }

    async fn fetch_and_persist_dataset(
        &self,
        language: Cs2Language,
        category: Cs2Category,
        force_refresh: bool,
        return_bytes: bool,
    ) -> Result<(Option<Vec<u8>>, SyncOutcome), Cs2ServiceError> {
        let epoch = self.cache_generation.load(Ordering::SeqCst);
        let meta_key = Self::meta_key(language, category);
        let has_file = !force_refresh && self.storage.exists(language, category).await;

        let disk_meta = if has_file {
            match self.storage.read_meta(language, category).await {
                Some(meta) => Some(meta),
                None => self.redis.get_json::<Cs2DatasetMeta>(&meta_key).await,
            }
        } else {
            None
        };

        let (etag, last_modified) = match (has_file, disk_meta.as_ref()) {
            (true, Some(meta)) => (meta.etag.as_deref(), meta.last_modified.as_deref()),
            _ => (None, None),
        };

        let fetched = match self
            .client
            .fetch_dataset(language, category, etag, last_modified)
            .await?
        {
            Cs2FetchResult::NotModified if has_file => {
                let maybe_bytes = if return_bytes {
                    self.storage.read_raw(language, category).await
                } else {
                    None
                };
                if return_bytes && maybe_bytes.is_none() {
                    self.client
                        .fetch_dataset(language, category, None, None)
                        .await?
                } else {
                    if let Some(mut meta) = disk_meta {
                        meta.synced_at = Self::now_iso();
                        let _ = self
                            .storage
                            .write_meta_atomic(language, category, &meta)
                            .await;
                        self.redis
                            .set_json(
                                &meta_key,
                                &meta,
                                saturating_ttl_i64(self.cache.meta_ttl_secs),
                            )
                            .await;
                    }
                    return Ok((maybe_bytes, SyncOutcome::NotModified));
                }
            }
            Cs2FetchResult::NotModified => {
                self.client
                    .fetch_dataset(language, category, None, None)
                    .await?
            }
            modified @ Cs2FetchResult::Modified { .. } => modified,
        };

        match fetched {
            Cs2FetchResult::Modified {
                bytes,
                etag,
                last_modified,
            } => {
                if self.cache_generation.load(Ordering::SeqCst) == epoch {
                    self.storage
                        .write_atomic(language, category, &bytes)
                        .await
                        .map_err(|_| Cs2ServiceError::StorageFailure)?;
                    let meta = Cs2DatasetMeta {
                        etag,
                        last_modified,
                        byte_size: bytes.len(),
                        synced_at: Self::now_iso(),
                    };
                    self.storage
                        .write_meta_atomic(language, category, &meta)
                        .await
                        .map_err(|_| Cs2ServiceError::StorageFailure)?;
                    self.redis
                        .set_json(
                            &meta_key,
                            &meta,
                            saturating_ttl_i64(self.cache.meta_ttl_secs),
                        )
                        .await;
                }
                let out = if return_bytes { Some(bytes) } else { None };
                Ok((out, SyncOutcome::Updated))
            }
            Cs2FetchResult::NotModified => Err(Cs2ServiceError::Transport),
        }
    }

    pub async fn search_category(
        &self,
        language: Cs2Language,
        category: Cs2Category,
        force_refresh: bool,
        keyword: &str,
    ) -> Result<Value, Cs2ServiceError> {
        let bytes = self
            .get_category_raw_bytes(language, category, force_refresh)
            .await?;
        let parsed: Value = sonic_rs::from_slice(&bytes).map_err(|_| Cs2ServiceError::Transport)?;
        Ok(filter_value_by_search(parsed, keyword))
    }

    pub async fn get_item_by_id(
        &self,
        language: Cs2Language,
        id: &str,
        force_refresh: bool,
    ) -> Result<Value, Cs2ServiceError> {
        let trimmed_id = id.trim();
        let item_key = Self::item_key(language, trimmed_id);

        if !force_refresh {
            if let Some(cached) = self.item_cache.get(&item_key).await {
                return Ok((*cached).clone());
            }
            if let Some(cached) = self.redis.get_json::<Value>(&item_key).await {
                self.item_cache
                    .insert(item_key, Arc::new(cached.clone()))
                    .await;
                return Ok(cached);
            }
        }

        let categories = Cs2Category::lookup_order_for_item_id(trimmed_id);
        for category in categories {
            let Ok(bytes) = self
                .get_category_raw_bytes(language, category, force_refresh)
                .await
            else {
                continue;
            };
            let Ok(parsed) = sonic_rs::from_slice::<Value>(&bytes) else {
                continue;
            };
            if let Some(found) = find_item_in_value(&parsed, trimmed_id) {
                self.item_cache
                    .insert(item_key.clone(), Arc::new(found.clone()))
                    .await;
                self.redis
                    .set_json(
                        &item_key,
                        &found,
                        saturating_ttl_i64(self.cache.item_ttl_secs),
                    )
                    .await;
                return Ok(found);
            }
        }

        Err(Cs2ServiceError::NotFound)
    }

    pub async fn get_status(&self) -> Cs2StatusResponse {
        let mut languages = Vec::with_capacity(Cs2Language::ALL.len());
        let mut fully_cached = 0usize;
        let expected_categories = Cs2Category::ALL.len();

        for lang in Cs2Language::ALL {
            let meta = lang.metadata();
            let cached_categories = self.storage.cached_categories_for_language(lang).await;
            let count = cached_categories.len();
            let is_fully_cached = count >= expected_categories;
            if is_fully_cached {
                fully_cached += 1;
            }
            languages.push(Cs2LanguageStatus {
                code: meta.code.to_owned(),
                name: meta.name.to_owned(),
                native_name: meta.native_name.to_owned(),
                cached_categories,
                total_cached_categories: count,
                is_fully_cached,
            });
        }

        let mem_job = self.sync_job.read().await.clone();
        let sync_job = match mem_job {
            Some(job) => Some(job),
            None => {
                self.redis
                    .get_json::<Cs2SyncJobStatus>(CS2_SYNC_STATE_KEY)
                    .await
            }
        };

        Cs2StatusResponse {
            total_languages: languages.len(),
            total_categories_per_language: expected_categories,
            fully_cached_languages: fully_cached,
            languages,
            sync_job,
        }
    }

    pub async fn trigger_sync(&self, target_languages: Vec<Cs2Language>) -> Cs2SyncJobStatus {
        let language_codes: Vec<String> = target_languages
            .iter()
            .map(|l| l.as_code().to_owned())
            .collect();
        let total_categories = target_languages.len() * Cs2Category::ALL.len();
        let initial_status = Cs2SyncJobStatus {
            status: String::from("running"),
            languages: language_codes,
            total_categories,
            completed_categories: 0,
            updated: 0,
            not_modified: 0,
            failed: 0,
            started_at: Self::now_iso(),
            finished_at: None,
            failures: Vec::new(),
        };

        {
            let mut guard = self.sync_job.write().await;
            if let Some(existing) = guard.as_ref()
                && existing.status == "running"
            {
                return existing.clone();
            }
            *guard = Some(initial_status.clone());
        }
        self.redis
            .set_json(
                CS2_SYNC_STATE_KEY,
                &initial_status,
                saturating_ttl_i64(self.cache.sync_state_ttl_secs),
            )
            .await;

        let service = self.clone();
        tokio::spawn(async move {
            service.run_sync_job(target_languages).await;
        });

        initial_status
    }

    async fn run_sync_job(&self, target_languages: Vec<Cs2Language>) {
        let concurrency = self.client.settings().local_concurrency.max(1);
        let semaphore = Arc::new(Semaphore::new(concurrency));
        let mut set = JoinSet::new();

        for lang in target_languages {
            for cat in Cs2Category::ALL {
                let svc = self.clone();
                let sem = Arc::clone(&semaphore);
                set.spawn(async move {
                    let Ok(_permit) = sem.acquire_owned().await else {
                        return (lang, cat, Err(Cs2ServiceError::Transport));
                    };
                    let res = svc.sync_single_dataset(lang, cat).await;
                    (lang, cat, res)
                });
            }
        }

        while let Some(joined) = set.join_next().await {
            let Ok((lang, cat, outcome)) = joined else {
                continue;
            };
            let snapshot = {
                let mut guard = self.sync_job.write().await;
                if let Some(job) = guard.as_mut() {
                    job.completed_categories += 1;
                    match outcome {
                        Ok(SyncOutcome::Updated) => job.updated += 1,
                        Ok(SyncOutcome::NotModified) => job.not_modified += 1,
                        Err(err) => {
                            job.failed += 1;
                            if job.failures.len() < MAX_TRACKED_SYNC_FAILURES {
                                job.failures.push(Cs2SyncFailure {
                                    language: lang.as_code().to_owned(),
                                    category: cat.as_slug().to_owned(),
                                    error: format!("{err:?}"),
                                });
                            }
                        }
                    }
                }
                guard.clone()
            };

            if let Some(job) = snapshot
                && (job.completed_categories % SYNC_PROGRESS_FLUSH_INTERVAL == 0
                    || job.completed_categories == job.total_categories)
            {
                self.redis
                    .set_json(
                        CS2_SYNC_STATE_KEY,
                        &job,
                        saturating_ttl_i64(self.cache.sync_state_ttl_secs),
                    )
                    .await;
            }
        }

        let final_snapshot = {
            let mut guard = self.sync_job.write().await;
            if let Some(job) = guard.as_mut() {
                job.status = if job.failed > 0 {
                    String::from("completed_with_errors")
                } else {
                    String::from("completed")
                };
                job.finished_at = Some(Self::now_iso());
            }
            guard.clone()
        };

        if let Some(job) = final_snapshot {
            self.redis
                .set_json(
                    CS2_SYNC_STATE_KEY,
                    &job,
                    saturating_ttl_i64(self.cache.sync_state_ttl_secs),
                )
                .await;
        }
    }

    async fn sync_single_dataset(
        &self,
        language: Cs2Language,
        category: Cs2Category,
    ) -> Result<SyncOutcome, Cs2ServiceError> {
        let meta_key = Self::meta_key(language, category);
        let lock = self.acquire_dataset_lock(&meta_key).await;
        let _lock_guard = lock.lock().await;

        let (_, outcome) = self
            .fetch_and_persist_dataset(language, category, false, false)
            .await?;
        Ok(outcome)
    }

    pub async fn purge_cache(&self, language: Option<Cs2Language>) -> Cs2PurgeResponse {
        self.cache_generation.fetch_add(1, Ordering::SeqCst);
        self.item_cache.invalidate_all();

        let (meta_pattern, item_pattern, deleted_files) = match language {
            Some(lang) => {
                let code = lang.as_code();
                (
                    format!("{CS2_META_PREFIX}{code}:*"),
                    format!("{CS2_ITEM_PREFIX}{code}:*"),
                    self.storage.purge_language(lang).await,
                )
            }
            None => (
                format!("{CS2_META_PREFIX}*"),
                format!("{CS2_ITEM_PREFIX}*"),
                self.storage.purge_all().await,
            ),
        };

        let mut keys = self.redis.scan_keys(&meta_pattern).await;
        keys.extend(self.redis.scan_keys(&item_pattern).await);
        let deleted_redis_keys = self.redis.del_keys(&keys).await;

        Cs2PurgeResponse {
            deleted_redis_keys,
            deleted_files,
        }
    }
}

fn saturating_ttl_i64(secs: u64) -> i64 {
    i64::try_from(secs).unwrap_or(i64::MAX)
}

fn filter_value_by_search(value: Value, keyword: &str) -> Value {
    let query = keyword.trim().to_ascii_lowercase();
    if query.is_empty() {
        return value;
    }

    match value {
        Value::Array(items) => {
            let filtered = items
                .into_iter()
                .filter(|item| item_matches_query(item, None, &query))
                .collect();
            Value::Array(filtered)
        }
        Value::Object(entries) => {
            let filtered = entries
                .into_iter()
                .filter(|(key, item)| item_matches_query(item, Some(key), &query))
                .collect();
            Value::Object(filtered)
        }
        other => other,
    }
}

fn item_matches_query(item: &Value, key: Option<&str>, lower_query: &str) -> bool {
    if let Some(obj_key) = key
        && obj_key.to_ascii_lowercase().contains(lower_query)
    {
        return true;
    }
    let Some(map) = item.as_object() else {
        return false;
    };
    ["name", "market_hash_name", "description"]
        .into_iter()
        .any(|field| {
            map.get(field)
                .and_then(Value::as_str)
                .is_some_and(|text| text.to_ascii_lowercase().contains(lower_query))
        })
}

fn find_item_in_value(value: &Value, target_id: &str) -> Option<Value> {
    match value {
        Value::Array(items) => items
            .iter()
            .find(|item| {
                item.get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|item_id| item_id == target_id)
            })
            .cloned(),
        Value::Object(map) => {
            if let Some(direct) = map.get(target_id) {
                return Some(direct.clone());
            }
            for entry in map.values() {
                if let Some(found) = find_item_in_value(entry, target_id) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{filter_value_by_search, find_item_in_value};

    #[test]
    fn search_filter_matches_array_and_object_collections() {
        let arr = json!([
            { "id": "skin-1", "name": "AWP | Dragon Lore", "description": "Rare sniper" },
            { "id": "skin-2", "name": "AK-47 | Redline", "description": "Rifle" }
        ]);
        let filtered_arr = filter_value_by_search(arr, "dragon");
        assert_eq!(filtered_arr.as_array().map(Vec::len), Some(1));

        let obj = json!({
            "crate-1": { "name": "Kilowatt Case" },
            "crate-2": { "name": "Revolution Case" }
        });
        let filtered_obj = filter_value_by_search(obj, "kilowatt");
        assert_eq!(filtered_obj.as_object().map(serde_json::Map::len), Some(1));
    }

    #[test]
    fn find_item_supports_array_and_nested_object_maps() {
        let arr = json!([{ "id": "agent-1", "name": "Agent" }]);
        assert_eq!(
            find_item_in_value(&arr, "agent-1").and_then(|v| v.get("name").cloned()),
            Some(json!("Agent"))
        );

        let obj = json!({
            "skins": {
                "skin-65604": { "id": "skin-65604", "name": "Lore" }
            }
        });
        assert_eq!(
            find_item_in_value(&obj, "skin-65604").and_then(|v| v.get("name").cloned()),
            Some(json!("Lore"))
        );
    }
}
