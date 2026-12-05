use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use moka::future::Cache;
use reqwest::Client;
use serde::Serialize;
use serde::de::DeserializeOwned;
use sqlx::MySqlPool;
use tokio::sync::Mutex;

use crate::features::steam::steam_id::resolve_steam_id64;
use crate::features::vipcore::client::{VipcoreClient, VipcoreUpstreamError};
use crate::features::vipcore::dto::{
    PlayerVipcoreModelsRaw, PlayerVipcoreModelsResponse, ResolvedVipcoreModel,
    VipcoreModelManifestEntry, VipcoreModelsData, VipcoreMvpsData, VipcorePurgeResponse,
    VipcoreWeaponsData,
};
use crate::features::vipcore::repo;
use crate::infra::config::VipcoreSettings;
use crate::infra::redis::RedisStore;

const VIPCORE_REDIS_PATTERN: &str = "vipcore:*";
type AssetLockMap = Arc<Mutex<HashMap<&'static str, Arc<Mutex<()>>>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VipcoreAsset {
    Models,
    ModelsManifest,
    Mvps,
    Weapons,
}

impl VipcoreAsset {
    #[must_use]
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Models => "models.jsonc",
            Self::ModelsManifest => "models-manifest.jsonc",
            Self::Mvps => "mvps.jsonc",
            Self::Weapons => "weapons.jsonc",
        }
    }

    #[must_use]
    pub const fn cache_key(self) -> &'static str {
        match self {
            Self::Models => "vipcore:models",
            Self::ModelsManifest => "vipcore:models-manifest",
            Self::Mvps => "vipcore:mvps",
            Self::Weapons => "vipcore:weapons",
        }
    }
}

#[derive(Debug)]
pub enum VipcoreServiceError {
    InvalidIdentifier,
    NotFound,
    CircuitOpen,
    RateLimited,
    UpstreamHttp(u16),
    InvalidPayload,
    Transport,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for VipcoreServiceError {
    fn from(value: sqlx::Error) -> Self {
        Self::Database(value)
    }
}

impl From<VipcoreUpstreamError> for VipcoreServiceError {
    fn from(value: VipcoreUpstreamError) -> Self {
        match value {
            VipcoreUpstreamError::NotFound => Self::NotFound,
            VipcoreUpstreamError::CircuitOpen => Self::CircuitOpen,
            VipcoreUpstreamError::ConcurrencyLimitReached => Self::RateLimited,
            VipcoreUpstreamError::HttpStatus(code) => Self::UpstreamHttp(code),
            VipcoreUpstreamError::InvalidPayload => Self::InvalidPayload,
            VipcoreUpstreamError::Transport => Self::Transport,
        }
    }
}

#[derive(Clone)]
pub struct VipcoreService {
    client: VipcoreClient,
    db: MySqlPool,
    redis: RedisStore,
    l1_raw: Cache<String, Arc<String>>,
    l1_models: Cache<&'static str, Arc<VipcoreModelsData>>,
    fetch_locks: AssetLockMap,
    cache_generation: Arc<AtomicU64>,
}

impl VipcoreService {
    #[must_use]
    pub fn new(
        http: Client,
        db: MySqlPool,
        redis: RedisStore,
        settings: VipcoreSettings,
        l1_max_capacity: u64,
    ) -> Self {
        let capacity = l1_max_capacity.max(1);
        let l1_raw = Cache::builder().max_capacity(capacity).build();
        let l1_models = Cache::builder().max_capacity(capacity).build();

        Self {
            client: VipcoreClient::new(http, settings),
            db,
            redis,
            l1_raw,
            l1_models,
            fetch_locks: Arc::new(Mutex::new(HashMap::new())),
            cache_generation: Arc::new(AtomicU64::new(0)),
        }
    }

    pub async fn get_models(&self) -> Result<Arc<VipcoreModelsData>, VipcoreServiceError> {
        let cache_key = VipcoreAsset::Models.cache_key();
        if let Some(cached) = self.l1_models.get(cache_key).await {
            return Ok(cached);
        }

        let epoch = self.cache_generation.load(Ordering::SeqCst);
        let (models_res, manifest_res) = tokio::join!(
            self.get_or_fetch::<VipcoreModelsData>(VipcoreAsset::Models),
            self.get_or_fetch::<Vec<VipcoreModelManifestEntry>>(VipcoreAsset::ModelsManifest),
        );
        let mut data = models_res?;
        match manifest_res {
            Ok(manifest) => merge_models_manifest(&mut data, manifest),
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "VIPCore models-manifest unavailable; serving catalog without manifest metadata"
                );
            }
        }
        let arc = Arc::new(data);
        if self.cache_generation.load(Ordering::SeqCst) == epoch {
            self.l1_models.insert(cache_key, Arc::clone(&arc)).await;
        }
        Ok(arc)
    }

    pub async fn get_mvps(&self) -> Result<VipcoreMvpsData, VipcoreServiceError> {
        self.get_or_fetch(VipcoreAsset::Mvps).await
    }

    pub async fn get_weapons(&self) -> Result<VipcoreWeaponsData, VipcoreServiceError> {
        self.get_or_fetch(VipcoreAsset::Weapons).await
    }

    pub async fn get_player_model(
        &self,
        raw_identifier: &str,
    ) -> Result<Option<PlayerVipcoreModelsResponse>, VipcoreServiceError> {
        let steam_id = resolve_steam_id_offline(raw_identifier).await?;
        let Some(row) = repo::find_player_model_by_steam_id(&self.db, &steam_id).await? else {
            return Ok(None);
        };

        let (ct, t) = if row.model_ct.is_some() || row.model_t.is_some() {
            let catalog = self.get_models().await?;
            let ct = row
                .model_ct
                .as_deref()
                .and_then(|id| find_model_in_catalog(&catalog, id));
            let t = row
                .model_t
                .as_deref()
                .and_then(|id| find_model_in_catalog(&catalog, id));
            (ct, t)
        } else {
            (None, None)
        };

        Ok(Some(PlayerVipcoreModelsResponse {
            steam_id64: row.steam_id,
            ct,
            t,
            raw: PlayerVipcoreModelsRaw {
                model_ct: row.model_ct,
                model_t: row.model_t,
            },
            last_selected_at: row.last_selected_at,
        }))
    }

    pub async fn purge_cache(&self) -> VipcorePurgeResponse {
        self.cache_generation.fetch_add(1, Ordering::SeqCst);
        self.l1_raw.run_pending_tasks().await;
        self.l1_models.run_pending_tasks().await;
        let cleared_l1_entries = self
            .l1_raw
            .entry_count()
            .saturating_add(self.l1_models.entry_count());

        self.l1_raw.invalidate_all();
        self.l1_models.invalidate_all();
        self.l1_raw.run_pending_tasks().await;
        self.l1_models.run_pending_tasks().await;

        let keys = self.redis.scan_keys(VIPCORE_REDIS_PATTERN).await;
        let deleted_redis_keys = self.redis.del_keys(&keys).await;

        VipcorePurgeResponse {
            deleted_redis_keys,
            cleared_l1_entries,
        }
    }

    async fn get_or_fetch<T>(&self, asset: VipcoreAsset) -> Result<T, VipcoreServiceError>
    where
        T: Serialize + DeserializeOwned + Sync,
    {
        let cache_key = asset.cache_key();
        if let Some(cached_raw) = self.l1_raw.get(cache_key).await
            && let Ok(parsed) = sonic_rs::from_str::<T>(&cached_raw)
        {
            return Ok(parsed);
        }

        let lock = self.acquire_lock(cache_key).await;
        let _guard = lock.lock().await;

        if let Some(cached_raw) = self.l1_raw.get(cache_key).await
            && let Ok(parsed) = sonic_rs::from_str::<T>(&cached_raw)
        {
            return Ok(parsed);
        }

        let epoch = self.cache_generation.load(Ordering::SeqCst);

        if let Some(from_redis) = self.redis.get_raw(cache_key).await
            && let Ok(parsed) = sonic_rs::from_str::<T>(&from_redis)
        {
            if self.cache_generation.load(Ordering::SeqCst) == epoch {
                self.l1_raw
                    .insert(cache_key.to_owned(), Arc::new(from_redis))
                    .await;
            }
            return Ok(parsed);
        }

        let fetched: T = self.client.fetch_jsonc(asset.file_name()).await?;
        let serialized =
            sonic_rs::to_string(&fetched).map_err(|_| VipcoreServiceError::InvalidPayload)?;
        if self.cache_generation.load(Ordering::SeqCst) == epoch {
            self.redis.set_json_persistent(cache_key, &fetched).await;
            self.l1_raw
                .insert(cache_key.to_owned(), Arc::new(serialized))
                .await;
        }

        Ok(fetched)
    }

    async fn acquire_lock(&self, key: &'static str) -> Arc<Mutex<()>> {
        let mut locks = self.fetch_locks.lock().await;
        Arc::clone(locks.entry(key).or_insert_with(|| Arc::new(Mutex::new(()))))
    }
}

pub async fn resolve_steam_id_offline(raw_identifier: &str) -> Result<String, VipcoreServiceError> {
    let trimmed = raw_identifier.trim();
    resolve_steam_id64(trimmed, |_| async { None })
        .await
        .ok_or(VipcoreServiceError::InvalidIdentifier)
}

pub fn merge_models_manifest(
    catalog: &mut VipcoreModelsData,
    manifest: Vec<VipcoreModelManifestEntry>,
) {
    let by_id: HashMap<String, VipcoreModelManifestEntry> = manifest
        .into_iter()
        .map(|entry| (entry.id.clone(), entry))
        .collect();

    for items in catalog.categories.values_mut() {
        for item in items.values_mut() {
            if let Some(meta) = by_id.get(&item.id) {
                if item.rarity.is_none() {
                    item.rarity = meta.rarity.clone();
                }
                if item.source.is_none() {
                    item.source = meta.source.clone();
                }
                if item.country.is_none() {
                    item.country = meta.country.clone();
                }
                if item.description.is_none() {
                    item.description = meta.description.clone();
                }
            }
        }
    }
}

#[must_use]
pub fn find_model_in_catalog(
    catalog: &VipcoreModelsData,
    model_id: &str,
) -> Option<ResolvedVipcoreModel> {
    if model_id.is_empty() {
        return None;
    }

    for (category_name, items) in &catalog.categories {
        for (display_name, item) in items {
            if item.id == model_id {
                return Some(ResolvedVipcoreModel {
                    id: item.id.clone(),
                    name: display_name.clone(),
                    category: category_name.clone(),
                    model: item.model.clone(),
                    rarity: item.rarity.clone(),
                    source: item.source.clone(),
                    country: item.country.clone(),
                    description: item.description.clone(),
                });
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use chrono::{TimeZone, Utc};

    use super::{find_model_in_catalog, merge_models_manifest, resolve_steam_id_offline};
    use crate::features::vipcore::dto::{
        PlayerVipcoreModelsRaw, PlayerVipcoreModelsResponse, VipcoreModelItem,
        VipcoreModelManifestEntry, VipcoreModelsData,
    };
    use crate::web::response::ApiResponse;

    fn sample_catalog() -> VipcoreModelsData {
        let mut private_items = BTreeMap::new();
        private_items.insert(
            String::from("Ellen Joe [ZZZ]"),
            VipcoreModelItem {
                id: String::from("ellen_joe"),
                model: String::from("characters/models/ellen_joe.vmdl"),
                rarity: None,
                source: None,
                country: None,
                description: None,
            },
        );

        let mut categories = BTreeMap::new();
        categories.insert(String::from("Private"), private_items);

        VipcoreModelsData {
            version: String::from("4.3"),
            categories,
        }
    }

    #[test]
    fn merges_manifest_metadata_into_catalog() {
        let mut catalog = sample_catalog();
        merge_models_manifest(
            &mut catalog,
            vec![VipcoreModelManifestEntry {
                id: String::from("ellen_joe"),
                rarity: Some(String::from("svip")),
                source: Some(String::from("Zenless Zone Zero")),
                country: Some(String::from("cn")),
                description: Some(String::from("<b>Ellen Joe</b>")),
            }],
        );

        let found = find_model_in_catalog(&catalog, "ellen_joe").expect("model should resolve");
        assert_eq!(found.rarity.as_deref(), Some("svip"));
        assert_eq!(found.source.as_deref(), Some("Zenless Zone Zero"));
        assert_eq!(found.country.as_deref(), Some("cn"));
        assert_eq!(found.description.as_deref(), Some("<b>Ellen Joe</b>"));
    }

    #[test]
    fn finds_model_across_categories() {
        let catalog = sample_catalog();
        let found = find_model_in_catalog(&catalog, "ellen_joe").expect("model should resolve");
        assert_eq!(found.id, "ellen_joe");
        assert_eq!(found.name, "Ellen Joe [ZZZ]");
        assert_eq!(found.category, "Private");
        assert_eq!(found.model, "characters/models/ellen_joe.vmdl");
        assert!(find_model_in_catalog(&catalog, "missing_model").is_none());
    }

    #[tokio::test]
    async fn resolves_offline_steam_identifiers() {
        let expected = "76561198028175941";
        assert_eq!(
            resolve_steam_id_offline(expected).await.ok().as_deref(),
            Some(expected)
        );
        assert_eq!(
            resolve_steam_id_offline("STEAM_0:1:33955106")
                .await
                .ok()
                .as_deref(),
            Some(expected)
        );
        assert_eq!(
            resolve_steam_id_offline("[U:1:67910213]")
                .await
                .ok()
                .as_deref(),
            Some(expected)
        );
        assert!(resolve_steam_id_offline("vanity-slug").await.is_err());
    }

    #[test]
    fn serializes_empty_player_model_as_null_data() {
        let envelope: ApiResponse<Option<PlayerVipcoreModelsResponse>> = ApiResponse {
            success: true,
            status_code: 200,
            error_code: None,
            message: String::from("Request successful"),
            data: Some(None),
            errors: None,
            meta: None,
            info: None,
        };
        let serialized = sonic_rs::to_string(&envelope).expect("envelope should serialize");
        assert!(serialized.contains("\"data\":null"));

        let populated = PlayerVipcoreModelsResponse {
            steam_id64: String::from("76561198028175941"),
            ct: find_model_in_catalog(&sample_catalog(), "ellen_joe"),
            t: None,
            raw: PlayerVipcoreModelsRaw {
                model_ct: Some(String::from("ellen_joe")),
                model_t: None,
            },
            last_selected_at: Utc.with_ymd_and_hms(2026, 10, 20, 0, 0, 0).single(),
        };
        let json = sonic_rs::to_string(&populated).expect("response should serialize");
        assert!(json.contains("\"steamId64\":\"76561198028175941\""));
        assert!(json.contains("\"modelCt\":\"ellen_joe\""));
    }
}
