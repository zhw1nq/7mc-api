use std::collections::HashMap;

use sqlx::MySqlPool;

use crate::features::cs2_catalog::service::Cs2CatalogService;
use crate::features::loadout::dto::{
    AgentDto, AgentPatchDto, AgentPatchesCategoryResponse, AgentsCategoryResponse, GloveDto,
    GlovesCategoryResponse, GraffitiCategoryResponse, GraffitiDto, KeychainDto, KnifeDto,
    KnivesCategoryResponse, MusicKitCategoryResponse, MusicKitDto, PinCategoryResponse, PinDto,
    RevisionResponse, StatTrakBatchRequest, StatTrakBatchResponse, StickerSlotDto,
    UpsertAgentPatchRequest, UpsertAgentRequest, UpsertGloveRequest, UpsertGraffitiRequest,
    UpsertKnifeRequest, UpsertMusicKitRequest, UpsertPinRequest, UpsertWeaponSkinRequest,
    WeaponFilterQuery, WeaponSkinDto, WeaponSkinsCategoryResponse,
};
use crate::features::loadout::model::{LoadoutCategory, LoadoutTeam};
use crate::features::loadout::repo::{self, RepoWriteError};
use crate::features::loadout::validator::{LoadoutValidator, ValidationFailure};
use crate::features::steam::steam_id::is_steam_id64;
use crate::infra::redis::RedisStore;
use crate::web::response::ApiFieldError;

#[derive(Debug)]
pub enum LoadoutServiceError {
    Validation(Vec<ApiFieldError>),
    Conflict(String),
    ServiceUnavailable(String),
    Database(sqlx::Error),
}

impl From<sqlx::Error> for LoadoutServiceError {
    fn from(value: sqlx::Error) -> Self {
        Self::Database(value)
    }
}

impl From<RepoWriteError> for LoadoutServiceError {
    fn from(value: RepoWriteError) -> Self {
        match value {
            RepoWriteError::RevisionMismatch => {
                Self::Conflict(String::from("Loadout revision conflict; refresh and retry"))
            }
            RepoWriteError::Database(err) => Self::Database(err),
        }
    }
}

impl From<ValidationFailure> for LoadoutServiceError {
    fn from(value: ValidationFailure) -> Self {
        match value {
            ValidationFailure::Fields(errors) => Self::Validation(errors),
            ValidationFailure::CatalogUnavailable => {
                Self::ServiceUnavailable(String::from("CS2 catalog is not available yet"))
            }
        }
    }
}

#[derive(Clone)]
pub struct LoadoutService {
    db: MySqlPool,
    redis: RedisStore,
    validator: LoadoutValidator,
    cache_ttl_secs: i64,
}

impl LoadoutService {
    #[must_use]
    pub fn new(
        db: MySqlPool,
        redis: RedisStore,
        cs2_catalog: Cs2CatalogService,
        catalog_l1_ttl_secs: u64,
        cache_ttl_secs: i64,
    ) -> Self {
        Self {
            db,
            redis,
            validator: LoadoutValidator::new(cs2_catalog, catalog_l1_ttl_secs),
            cache_ttl_secs: cache_ttl_secs.max(1),
        }
    }

    fn cache_key(category: LoadoutCategory, steam_id64: &str) -> String {
        format!("loadout:v1:{}:{steam_id64}", category.as_str())
    }

    async fn invalidate(&self, category: LoadoutCategory, steam_id64: &str) {
        let key = Self::cache_key(category, steam_id64);
        let _ = self.redis.del_keys(&[key]).await;
    }

    pub async fn get_weapons(
        &self,
        steam_id64: &str,
        filter: Option<&WeaponFilterQuery>,
    ) -> Result<WeaponSkinsCategoryResponse, LoadoutServiceError> {
        let filter_team = match filter.and_then(|q| q.team.as_deref()) {
            Some(raw) => {
                let team = LoadoutTeam::from_str_side(raw).ok_or_else(|| {
                    LoadoutServiceError::Validation(vec![ApiFieldError {
                        field: String::from("team"),
                        message: String::from("Team must be ct or t"),
                        code: None,
                    }])
                })?;
                Some(team)
            }
            None => None,
        };
        let filter_defindex = filter.and_then(|q| q.defindex);

        let full = self.get_weapons_cached(steam_id64).await?;
        if filter_team.is_none() && filter_defindex.is_none() {
            return Ok(full);
        }

        let items = full
            .items
            .into_iter()
            .filter(|item| {
                filter_team.is_none_or(|t| item.team == t)
                    && filter_defindex.is_none_or(|d| item.weapon_defindex == d)
            })
            .collect();

        Ok(WeaponSkinsCategoryResponse {
            revision: full.revision,
            items,
        })
    }

    async fn get_weapons_cached(
        &self,
        steam_id64: &str,
    ) -> Result<WeaponSkinsCategoryResponse, LoadoutServiceError> {
        let key = Self::cache_key(LoadoutCategory::Weapons, steam_id64);
        if let Some(cached) = self
            .redis
            .get_json::<WeaponSkinsCategoryResponse>(&key)
            .await
        {
            return Ok(cached);
        }

        let (revision, skins, stickers, keychains) =
            repo::list_weapon_skins(&self.db, steam_id64).await?;

        let mut sticker_map: HashMap<String, Vec<StickerSlotDto>> = HashMap::new();
        for st in stickers {
            sticker_map
                .entry(st.skin_id)
                .or_default()
                .push(StickerSlotDto {
                    slot: st.slot,
                    sticker_id: st.sticker_id,
                    schema_id: st.schema_id,
                    offset_x: st.offset_x,
                    offset_y: st.offset_y,
                    wear: st.wear,
                    scale: st.scale,
                    rotation: st.rotation,
                });
        }

        let mut keychain_map: HashMap<String, KeychainDto> = HashMap::new();
        for kc in keychains {
            keychain_map.insert(
                kc.skin_id,
                KeychainDto {
                    keychain_id: kc.keychain_id,
                    offset_x: kc.offset_x,
                    offset_y: kc.offset_y,
                    offset_z: kc.offset_z,
                    seed: kc.seed,
                },
            );
        }

        let items = skins
            .into_iter()
            .filter_map(|row| {
                let team = LoadoutTeam::from_db(row.team)?;
                Some(WeaponSkinDto {
                    team,
                    weapon_defindex: row.weapon_defindex,
                    paint_id: row.paint_id,
                    wear: row.wear,
                    seed: row.seed,
                    nametag: row.nametag,
                    stattrak: row.stattrak,
                    stattrak_count: row.stattrak_count,
                    stickers: sticker_map.remove(&row.id).unwrap_or_default(),
                    keychain: keychain_map.remove(&row.id),
                })
            })
            .collect();

        let resp = WeaponSkinsCategoryResponse { revision, items };
        self.redis.set_json(&key, &resp, self.cache_ttl_secs).await;
        Ok(resp)
    }

    pub async fn upsert_weapon(
        &self,
        steam_id64: &str,
        team: LoadoutTeam,
        defindex: u16,
        req: &UpsertWeaponSkinRequest,
        expected_revision: Option<u64>,
    ) -> Result<RevisionResponse, LoadoutServiceError> {
        let stickers = req.stickers.as_deref().unwrap_or(&[]);
        let cleaned_nametag = self
            .validator
            .validate_weapon_skin(
                defindex,
                req.paint_id,
                req.wear,
                req.seed,
                req.nametag.as_deref(),
                stickers,
                req.keychain.as_ref(),
            )
            .await?;

        let revision = repo::upsert_weapon_skin(
            &self.db,
            steam_id64,
            team,
            defindex,
            req.paint_id,
            req.wear,
            req.seed,
            cleaned_nametag.as_deref(),
            req.stattrak,
            req.stattrak_count,
            stickers,
            req.keychain.as_ref(),
            expected_revision,
        )
        .await?;

        self.invalidate(LoadoutCategory::Weapons, steam_id64).await;
        Ok(RevisionResponse { revision })
    }

    pub async fn delete_weapon(
        &self,
        steam_id64: &str,
        team: LoadoutTeam,
        defindex: u16,
        expected_revision: Option<u64>,
    ) -> Result<RevisionResponse, LoadoutServiceError> {
        let revision =
            repo::delete_weapon_skin(&self.db, steam_id64, team, defindex, expected_revision)
                .await?;
        self.invalidate(LoadoutCategory::Weapons, steam_id64).await;
        Ok(RevisionResponse { revision })
    }

    pub async fn reset_weapon_stattrak(
        &self,
        steam_id64: &str,
        team: LoadoutTeam,
        defindex: u16,
        expected_revision: Option<u64>,
    ) -> Result<RevisionResponse, LoadoutServiceError> {
        let revision =
            repo::reset_weapon_stattrak(&self.db, steam_id64, team, defindex, expected_revision)
                .await?;
        self.invalidate(LoadoutCategory::Weapons, steam_id64).await;
        Ok(RevisionResponse { revision })
    }

    pub async fn get_knives(
        &self,
        steam_id64: &str,
        active_only: bool,
    ) -> Result<KnivesCategoryResponse, LoadoutServiceError> {
        let key = Self::cache_key(LoadoutCategory::Knives, steam_id64);
        let full = if let Some(cached) = self.redis.get_json::<KnivesCategoryResponse>(&key).await {
            cached
        } else {
            let (revision, rows) = repo::list_knives(&self.db, steam_id64, false).await?;
            let items = rows
                .into_iter()
                .filter_map(|row| {
                    let team = LoadoutTeam::from_db(row.team)?;
                    Some(KnifeDto {
                        team,
                        knife_defindex: row.knife_defindex,
                        is_active: row.is_active,
                        paint_id: row.paint_id,
                        wear: row.wear,
                        seed: row.seed,
                        nametag: row.nametag,
                        stattrak: row.stattrak,
                        stattrak_count: row.stattrak_count,
                    })
                })
                .collect();
            let resp = KnivesCategoryResponse { revision, items };
            self.redis.set_json(&key, &resp, self.cache_ttl_secs).await;
            resp
        };

        if !active_only {
            return Ok(full);
        }

        let items = full.items.into_iter().filter(|k| k.is_active).collect();
        Ok(KnivesCategoryResponse {
            revision: full.revision,
            items,
        })
    }

    pub async fn upsert_knife(
        &self,
        steam_id64: &str,
        team: LoadoutTeam,
        req: &UpsertKnifeRequest,
        expected_revision: Option<u64>,
    ) -> Result<RevisionResponse, LoadoutServiceError> {
        let cleaned_nametag = self
            .validator
            .validate_knife(
                req.knife_defindex,
                req.paint_id,
                req.wear,
                req.seed,
                req.nametag.as_deref(),
            )
            .await?;

        let revision = repo::upsert_knife(
            &self.db,
            steam_id64,
            team,
            req.knife_defindex,
            req.paint_id,
            req.wear,
            req.seed,
            cleaned_nametag.as_deref(),
            req.stattrak,
            req.stattrak_count,
            expected_revision,
        )
        .await?;

        self.invalidate(LoadoutCategory::Knives, steam_id64).await;
        Ok(RevisionResponse { revision })
    }

    pub async fn deactivate_knife(
        &self,
        steam_id64: &str,
        team: LoadoutTeam,
        expected_revision: Option<u64>,
    ) -> Result<RevisionResponse, LoadoutServiceError> {
        let revision =
            repo::deactivate_knife(&self.db, steam_id64, team, expected_revision).await?;
        self.invalidate(LoadoutCategory::Knives, steam_id64).await;
        Ok(RevisionResponse { revision })
    }

    pub async fn reset_knife_stattrak(
        &self,
        steam_id64: &str,
        team: LoadoutTeam,
        defindex: u16,
        expected_revision: Option<u64>,
    ) -> Result<RevisionResponse, LoadoutServiceError> {
        let revision =
            repo::reset_knife_stattrak(&self.db, steam_id64, team, defindex, expected_revision)
                .await?;
        self.invalidate(LoadoutCategory::Knives, steam_id64).await;
        Ok(RevisionResponse { revision })
    }

    pub async fn get_gloves(
        &self,
        steam_id64: &str,
        active_only: bool,
    ) -> Result<GlovesCategoryResponse, LoadoutServiceError> {
        let key = Self::cache_key(LoadoutCategory::Gloves, steam_id64);
        let full = if let Some(cached) = self.redis.get_json::<GlovesCategoryResponse>(&key).await {
            cached
        } else {
            let (revision, rows) = repo::list_gloves(&self.db, steam_id64, false).await?;
            let items = rows
                .into_iter()
                .filter_map(|row| {
                    let team = LoadoutTeam::from_db(row.team)?;
                    Some(GloveDto {
                        team,
                        glove_defindex: row.glove_defindex,
                        is_active: row.is_active,
                        paint_id: row.paint_id,
                        wear: row.wear,
                        seed: row.seed,
                    })
                })
                .collect();
            let resp = GlovesCategoryResponse { revision, items };
            self.redis.set_json(&key, &resp, self.cache_ttl_secs).await;
            resp
        };

        if !active_only {
            return Ok(full);
        }

        let items = full.items.into_iter().filter(|g| g.is_active).collect();
        Ok(GlovesCategoryResponse {
            revision: full.revision,
            items,
        })
    }

    pub async fn upsert_glove(
        &self,
        steam_id64: &str,
        team: LoadoutTeam,
        req: &UpsertGloveRequest,
        expected_revision: Option<u64>,
    ) -> Result<RevisionResponse, LoadoutServiceError> {
        self.validator
            .validate_glove(req.glove_defindex, req.paint_id, req.wear, req.seed)
            .await?;

        let revision = repo::upsert_glove(
            &self.db,
            steam_id64,
            team,
            req.glove_defindex,
            req.paint_id,
            req.wear,
            req.seed,
            expected_revision,
        )
        .await?;

        self.invalidate(LoadoutCategory::Gloves, steam_id64).await;
        Ok(RevisionResponse { revision })
    }

    pub async fn deactivate_glove(
        &self,
        steam_id64: &str,
        team: LoadoutTeam,
        expected_revision: Option<u64>,
    ) -> Result<RevisionResponse, LoadoutServiceError> {
        let revision =
            repo::deactivate_glove(&self.db, steam_id64, team, expected_revision).await?;
        self.invalidate(LoadoutCategory::Gloves, steam_id64).await;
        Ok(RevisionResponse { revision })
    }

    pub async fn get_agents(
        &self,
        steam_id64: &str,
    ) -> Result<AgentsCategoryResponse, LoadoutServiceError> {
        let key = Self::cache_key(LoadoutCategory::Agents, steam_id64);
        if let Some(cached) = self.redis.get_json::<AgentsCategoryResponse>(&key).await {
            return Ok(cached);
        }

        let (revision, agent_rows, patch_rows) =
            repo::list_agents_and_patches(&self.db, steam_id64).await?;

        let agents = agent_rows
            .into_iter()
            .filter_map(|row| {
                let team = LoadoutTeam::from_db(row.team)?;
                Some(AgentDto {
                    team,
                    agent_defindex: row.agent_defindex,
                })
            })
            .collect();

        let patches = patch_rows
            .into_iter()
            .filter_map(|row| {
                let team = LoadoutTeam::from_db(row.team)?;
                Some(AgentPatchDto {
                    team,
                    slot: row.slot,
                    patch_id: row.patch_id,
                })
            })
            .collect();

        let resp = AgentsCategoryResponse {
            revision,
            agents,
            patches,
        };
        self.redis.set_json(&key, &resp, self.cache_ttl_secs).await;
        Ok(resp)
    }

    pub async fn get_agent_patches(
        &self,
        steam_id64: &str,
    ) -> Result<AgentPatchesCategoryResponse, LoadoutServiceError> {
        let full = self.get_agents(steam_id64).await?;
        Ok(AgentPatchesCategoryResponse {
            revision: full.revision,
            items: full.patches,
        })
    }

    pub async fn upsert_agent(
        &self,
        steam_id64: &str,
        team: LoadoutTeam,
        req: &UpsertAgentRequest,
        expected_revision: Option<u64>,
    ) -> Result<RevisionResponse, LoadoutServiceError> {
        self.validator
            .validate_agent(team, req.agent_defindex)
            .await?;
        let revision = repo::upsert_agent(
            &self.db,
            steam_id64,
            team,
            req.agent_defindex,
            expected_revision,
        )
        .await?;
        self.invalidate(LoadoutCategory::Agents, steam_id64).await;
        Ok(RevisionResponse { revision })
    }

    pub async fn delete_agent(
        &self,
        steam_id64: &str,
        team: LoadoutTeam,
        expected_revision: Option<u64>,
    ) -> Result<RevisionResponse, LoadoutServiceError> {
        let revision = repo::delete_agent(&self.db, steam_id64, team, expected_revision).await?;
        self.invalidate(LoadoutCategory::Agents, steam_id64).await;
        Ok(RevisionResponse { revision })
    }

    pub async fn upsert_agent_patch(
        &self,
        steam_id64: &str,
        team: LoadoutTeam,
        slot: u8,
        req: &UpsertAgentPatchRequest,
        expected_revision: Option<u64>,
    ) -> Result<RevisionResponse, LoadoutServiceError> {
        self.validator.validate_agent_patch(req.patch_id).await?;
        let revision = repo::upsert_agent_patch(
            &self.db,
            steam_id64,
            team,
            slot,
            req.patch_id,
            expected_revision,
        )
        .await?;
        self.invalidate(LoadoutCategory::Agents, steam_id64).await;
        Ok(RevisionResponse { revision })
    }

    pub async fn delete_agent_patch(
        &self,
        steam_id64: &str,
        team: LoadoutTeam,
        slot: u8,
        expected_revision: Option<u64>,
    ) -> Result<RevisionResponse, LoadoutServiceError> {
        let revision =
            repo::delete_agent_patch(&self.db, steam_id64, team, slot, expected_revision).await?;
        self.invalidate(LoadoutCategory::Agents, steam_id64).await;
        Ok(RevisionResponse { revision })
    }

    pub async fn get_music_kit(
        &self,
        steam_id64: &str,
    ) -> Result<MusicKitCategoryResponse, LoadoutServiceError> {
        let key = Self::cache_key(LoadoutCategory::MusicKit, steam_id64);
        if let Some(cached) = self.redis.get_json::<MusicKitCategoryResponse>(&key).await {
            return Ok(cached);
        }
        let (revision, row) = repo::get_music_kit(&self.db, steam_id64).await?;
        let resp = MusicKitCategoryResponse {
            revision,
            item: row.map(|r| MusicKitDto {
                music_kit_id: r.music_kit_id,
            }),
        };
        self.redis.set_json(&key, &resp, self.cache_ttl_secs).await;
        Ok(resp)
    }

    pub async fn upsert_music_kit(
        &self,
        steam_id64: &str,
        req: &UpsertMusicKitRequest,
        expected_revision: Option<u64>,
    ) -> Result<RevisionResponse, LoadoutServiceError> {
        self.validator.validate_music_kit(req.music_kit_id).await?;
        let revision =
            repo::upsert_music_kit(&self.db, steam_id64, req.music_kit_id, expected_revision)
                .await?;
        self.invalidate(LoadoutCategory::MusicKit, steam_id64).await;
        Ok(RevisionResponse { revision })
    }

    pub async fn delete_music_kit(
        &self,
        steam_id64: &str,
        expected_revision: Option<u64>,
    ) -> Result<RevisionResponse, LoadoutServiceError> {
        let revision = repo::delete_music_kit(&self.db, steam_id64, expected_revision).await?;
        self.invalidate(LoadoutCategory::MusicKit, steam_id64).await;
        Ok(RevisionResponse { revision })
    }

    pub async fn get_pin(
        &self,
        steam_id64: &str,
    ) -> Result<PinCategoryResponse, LoadoutServiceError> {
        let key = Self::cache_key(LoadoutCategory::Pin, steam_id64);
        if let Some(cached) = self.redis.get_json::<PinCategoryResponse>(&key).await {
            return Ok(cached);
        }
        let (revision, row) = repo::get_pin(&self.db, steam_id64).await?;
        let resp = PinCategoryResponse {
            revision,
            item: row.map(|r| PinDto { pin_id: r.pin_id }),
        };
        self.redis.set_json(&key, &resp, self.cache_ttl_secs).await;
        Ok(resp)
    }

    pub async fn upsert_pin(
        &self,
        steam_id64: &str,
        req: &UpsertPinRequest,
        expected_revision: Option<u64>,
    ) -> Result<RevisionResponse, LoadoutServiceError> {
        self.validator.validate_pin(req.pin_id).await?;
        let revision =
            repo::upsert_pin(&self.db, steam_id64, req.pin_id, expected_revision).await?;
        self.invalidate(LoadoutCategory::Pin, steam_id64).await;
        Ok(RevisionResponse { revision })
    }

    pub async fn delete_pin(
        &self,
        steam_id64: &str,
        expected_revision: Option<u64>,
    ) -> Result<RevisionResponse, LoadoutServiceError> {
        let revision = repo::delete_pin(&self.db, steam_id64, expected_revision).await?;
        self.invalidate(LoadoutCategory::Pin, steam_id64).await;
        Ok(RevisionResponse { revision })
    }

    pub async fn get_graffiti(
        &self,
        steam_id64: &str,
    ) -> Result<GraffitiCategoryResponse, LoadoutServiceError> {
        let key = Self::cache_key(LoadoutCategory::Graffiti, steam_id64);
        if let Some(cached) = self.redis.get_json::<GraffitiCategoryResponse>(&key).await {
            return Ok(cached);
        }
        let (revision, row) = repo::get_graffiti(&self.db, steam_id64).await?;
        let resp = GraffitiCategoryResponse {
            revision,
            item: row.map(|r| GraffitiDto {
                graffiti_id: r.graffiti_id,
                tint_id: r.tint_id,
            }),
        };
        self.redis.set_json(&key, &resp, self.cache_ttl_secs).await;
        Ok(resp)
    }

    pub async fn upsert_graffiti(
        &self,
        steam_id64: &str,
        req: &UpsertGraffitiRequest,
        expected_revision: Option<u64>,
    ) -> Result<RevisionResponse, LoadoutServiceError> {
        self.validator
            .validate_graffiti(req.graffiti_id, req.tint_id)
            .await?;
        let revision = repo::upsert_graffiti(
            &self.db,
            steam_id64,
            req.graffiti_id,
            req.tint_id,
            expected_revision,
        )
        .await?;
        self.invalidate(LoadoutCategory::Graffiti, steam_id64).await;
        Ok(RevisionResponse { revision })
    }

    pub async fn delete_graffiti(
        &self,
        steam_id64: &str,
        expected_revision: Option<u64>,
    ) -> Result<RevisionResponse, LoadoutServiceError> {
        let revision = repo::delete_graffiti(&self.db, steam_id64, expected_revision).await?;
        self.invalidate(LoadoutCategory::Graffiti, steam_id64).await;
        Ok(RevisionResponse { revision })
    }

    pub async fn increment_stattrak_batch(
        &self,
        req: &StatTrakBatchRequest,
    ) -> Result<StatTrakBatchResponse, LoadoutServiceError> {
        let mut errors = Vec::new();
        for (idx, item) in req.items.iter().enumerate() {
            if !is_steam_id64(&item.steam_id64) {
                errors.push(ApiFieldError {
                    field: format!("items[{idx}].steamId64"),
                    message: String::from("Invalid SteamID64"),
                    code: None,
                });
            }
            if LoadoutTeam::from_db(item.team).is_none() {
                errors.push(ApiFieldError {
                    field: format!("items[{idx}].team"),
                    message: String::from("Team must be 2 or 3"),
                    code: None,
                });
            }
        }
        if !errors.is_empty() {
            return Err(LoadoutServiceError::Validation(errors));
        }

        let idem_key = format!("loadout:st:idem:{}", req.idempotency_key.trim());
        if let Ok(false) = self.redis.set_if_absent(&idem_key, "1", 300).await {
            return Ok(StatTrakBatchResponse {
                updated: 0,
                duplicate: true,
            });
        }

        let (updated, touched) = repo::increment_stattrak_batch(&self.db, &req.items).await?;
        for (steam_id64, category) in touched {
            self.invalidate(category, &steam_id64).await;
        }

        Ok(StatTrakBatchResponse {
            updated,
            duplicate: false,
        })
    }
}
