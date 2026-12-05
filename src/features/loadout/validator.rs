use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use moka::future::Cache;
use serde::Deserialize;

use crate::features::cs2_catalog::catalog::{Cs2Category, Cs2Language};
use crate::features::cs2_catalog::service::Cs2CatalogService;
use crate::features::loadout::dto::{KeychainDto, StickerSlotDto};
use crate::features::loadout::model::LoadoutTeam;
use crate::web::response::ApiFieldError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SkinKind {
    Weapon,
    Knife,
    Glove,
}

#[derive(Clone, Copy, Debug)]
struct FloatBounds {
    min_float: f64,
    max_float: f64,
}

#[derive(Clone, Debug, Default)]
struct SkinsCatalogIndex {
    kinds: HashMap<u16, SkinKind>,
    paints: HashMap<(SkinKind, u16, u32), FloatBounds>,
}

#[derive(Clone)]
pub struct LoadoutValidator {
    cs2_catalog: Cs2CatalogService,
    skins_cache: Cache<(), Arc<SkinsCatalogIndex>>,
    agents_cache: Cache<(), Arc<HashMap<u32, LoadoutTeam>>>,
    stickers_cache: Cache<(), Arc<HashSet<u32>>>,
    keychains_cache: Cache<(), Arc<HashSet<u32>>>,
    patches_cache: Cache<(), Arc<HashSet<u32>>>,
    music_kits_cache: Cache<(), Arc<HashSet<u32>>>,
    pins_cache: Cache<(), Arc<HashSet<u32>>>,
    graffiti_cache: Cache<(), Arc<HashSet<u32>>>,
}

#[derive(Debug)]
pub enum ValidationFailure {
    Fields(Vec<ApiFieldError>),
    CatalogUnavailable,
}

#[derive(Deserialize)]
struct RawSkinItem {
    weapon: Option<RawSkinWeapon>,
    category: Option<RawSkinCategory>,
    paint_index: Option<String>,
    min_float: Option<f64>,
    max_float: Option<f64>,
}

#[derive(Deserialize)]
struct RawSkinWeapon {
    weapon_id: Option<u16>,
}

#[derive(Deserialize)]
struct RawSkinCategory {
    id: Option<String>,
}

#[derive(Deserialize)]
struct RawAgentItem {
    id: String,
    def_index: Option<serde_json::Value>,
    team: Option<RawAgentTeam>,
}

#[derive(Deserialize)]
struct RawAgentTeam {
    id: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct RawGenericIdItem {
    id: String,
    def_index: Option<serde_json::Value>,
}

impl LoadoutValidator {
    #[must_use]
    pub fn new(cs2_catalog: Cs2CatalogService, ttl_secs: u64) -> Self {
        let ttl = Duration::from_secs(ttl_secs.max(10));
        Self {
            cs2_catalog,
            skins_cache: Cache::builder().max_capacity(1).time_to_live(ttl).build(),
            agents_cache: Cache::builder().max_capacity(1).time_to_live(ttl).build(),
            stickers_cache: Cache::builder().max_capacity(1).time_to_live(ttl).build(),
            keychains_cache: Cache::builder().max_capacity(1).time_to_live(ttl).build(),
            patches_cache: Cache::builder().max_capacity(1).time_to_live(ttl).build(),
            music_kits_cache: Cache::builder().max_capacity(1).time_to_live(ttl).build(),
            pins_cache: Cache::builder().max_capacity(1).time_to_live(ttl).build(),
            graffiti_cache: Cache::builder().max_capacity(1).time_to_live(ttl).build(),
        }
    }

    pub async fn validate_weapon_skin(
        &self,
        defindex: u16,
        paint_id: u32,
        wear: f64,
        seed: u16,
        nametag: Option<&str>,
        stickers: &[StickerSlotDto],
        keychain: Option<&KeychainDto>,
    ) -> Result<Option<String>, ValidationFailure> {
        let mut errors = Vec::new();
        self.check_skin(SkinKind::Weapon, defindex, paint_id, wear, &mut errors)
            .await?;

        if seed > 1000 {
            push_err(&mut errors, "seed", "Seed must be between 0 and 1000");
        }
        let cleaned_nametag = validate_nametag(nametag, &mut errors);

        if !stickers.is_empty() {
            let sticker_ids = self
                .get_id_set(Cs2Category::Stickers, &self.stickers_cache)
                .await?;
            let mut seen_slots = HashSet::with_capacity(stickers.len());
            for (idx, sticker) in stickers.iter().enumerate() {
                if sticker.slot > 5 {
                    push_err(
                        &mut errors,
                        format!("stickers[{idx}].slot"),
                        "Slot must be 0..=5",
                    );
                } else if !seen_slots.insert(sticker.slot) {
                    push_err(
                        &mut errors,
                        format!("stickers[{idx}].slot"),
                        "Duplicate sticker slot",
                    );
                }
                if !sticker_ids.contains(&sticker.sticker_id) {
                    push_err(
                        &mut errors,
                        format!("stickers[{idx}].stickerId"),
                        "Unknown sticker ID",
                    );
                }
                if !sticker.offset_x.is_finite() || !sticker.offset_y.is_finite() {
                    push_err(
                        &mut errors,
                        format!("stickers[{idx}]"),
                        "Sticker offset must be finite",
                    );
                }
                if !sticker.wear.is_finite() || !(0.0..=1.0).contains(&sticker.wear) {
                    push_err(
                        &mut errors,
                        format!("stickers[{idx}].wear"),
                        "Wear must be 0.0..=1.0",
                    );
                }
                if !sticker.scale.is_finite() || !(0.05..=5.0).contains(&sticker.scale) {
                    push_err(
                        &mut errors,
                        format!("stickers[{idx}].scale"),
                        "Scale must be 0.05..=5.0",
                    );
                }
                if !sticker.rotation.is_finite() || !(-360.0..=360.0).contains(&sticker.rotation) {
                    push_err(
                        &mut errors,
                        format!("stickers[{idx}].rotation"),
                        "Rotation must be -360..=360",
                    );
                }
            }
        }

        if let Some(kc) = keychain {
            let keychain_ids = self
                .get_id_set(Cs2Category::Keychains, &self.keychains_cache)
                .await?;
            if !keychain_ids.contains(&kc.keychain_id) {
                push_err(&mut errors, "keychain.keychainId", "Unknown keychain ID");
            }
            if !kc.offset_x.is_finite() || !kc.offset_y.is_finite() || !kc.offset_z.is_finite() {
                push_err(&mut errors, "keychain", "Keychain offsets must be finite");
            }
        }

        finish_errors(errors)?;
        Ok(cleaned_nametag)
    }

    pub async fn validate_knife(
        &self,
        defindex: u16,
        paint_id: u32,
        wear: f64,
        seed: u16,
        nametag: Option<&str>,
    ) -> Result<Option<String>, ValidationFailure> {
        let mut errors = Vec::new();
        self.check_skin(SkinKind::Knife, defindex, paint_id, wear, &mut errors)
            .await?;
        if seed > 1000 {
            push_err(&mut errors, "seed", "Seed must be between 0 and 1000");
        }
        let cleaned_nametag = validate_nametag(nametag, &mut errors);
        finish_errors(errors)?;
        Ok(cleaned_nametag)
    }

    pub async fn validate_glove(
        &self,
        defindex: u16,
        paint_id: u32,
        wear: f64,
        seed: u16,
    ) -> Result<(), ValidationFailure> {
        let mut errors = Vec::new();
        if paint_id == 0 {
            push_err(
                &mut errors,
                "paintId",
                "Glove paint ID must be greater than 0",
            );
        } else {
            self.check_skin(SkinKind::Glove, defindex, paint_id, wear, &mut errors)
                .await?;
        }
        if seed > 1000 {
            push_err(&mut errors, "seed", "Seed must be between 0 and 1000");
        }
        finish_errors(errors)
    }

    pub async fn validate_agent(
        &self,
        team: LoadoutTeam,
        agent_defindex: u32,
    ) -> Result<(), ValidationFailure> {
        let agents = self.get_agents_index().await?;
        let mut errors = Vec::new();
        match agents.get(&agent_defindex) {
            Some(expected_team) if *expected_team == team => {}
            Some(_) => push_err(
                &mut errors,
                "agentDefindex",
                "Agent does not belong to this team",
            ),
            None => push_err(&mut errors, "agentDefindex", "Unknown agent defindex"),
        }
        finish_errors(errors)
    }

    pub async fn validate_agent_patch(&self, patch_id: u32) -> Result<(), ValidationFailure> {
        if patch_id == 0 {
            return Ok(());
        }
        let patches = self
            .get_id_set(Cs2Category::Patches, &self.patches_cache)
            .await?;
        let mut errors = Vec::new();
        if !patches.contains(&patch_id) {
            push_err(&mut errors, "patchId", "Unknown patch ID");
        }
        finish_errors(errors)
    }

    pub async fn validate_music_kit(&self, music_kit_id: u32) -> Result<(), ValidationFailure> {
        let kits = self
            .get_id_set(Cs2Category::MusicKits, &self.music_kits_cache)
            .await?;
        let mut errors = Vec::new();
        if !kits.contains(&music_kit_id) {
            push_err(&mut errors, "musicKitId", "Unknown music kit ID");
        }
        finish_errors(errors)
    }

    pub async fn validate_pin(&self, pin_id: u32) -> Result<(), ValidationFailure> {
        let pins = self
            .get_id_set(Cs2Category::Collectibles, &self.pins_cache)
            .await?;
        let mut errors = Vec::new();
        if !pins.contains(&pin_id) {
            push_err(&mut errors, "pinId", "Unknown collectible pin ID");
        }
        finish_errors(errors)
    }

    pub async fn validate_graffiti(
        &self,
        graffiti_id: u32,
        tint_id: u32,
    ) -> Result<(), ValidationFailure> {
        let graffiti = self
            .get_id_set(Cs2Category::Graffiti, &self.graffiti_cache)
            .await?;
        let mut errors = Vec::new();
        if !graffiti.contains(&graffiti_id) {
            push_err(&mut errors, "graffitiId", "Unknown graffiti ID");
        }
        if tint_id > 20 {
            push_err(&mut errors, "tintId", "Tint ID must be between 0 and 20");
        }
        finish_errors(errors)
    }

    async fn check_skin(
        &self,
        expected_kind: SkinKind,
        defindex: u16,
        paint_id: u32,
        wear: f64,
        errors: &mut Vec<ApiFieldError>,
    ) -> Result<(), ValidationFailure> {
        let index = self.get_skins_index().await?;
        let Some(actual_kind) = index.kinds.get(&defindex).copied() else {
            push_err(errors, "defindex", "Unknown item defindex");
            return Ok(());
        };
        if actual_kind != expected_kind {
            push_err(errors, "defindex", "Item defindex does not match category");
            return Ok(());
        }

        if !wear.is_finite() {
            push_err(errors, "wear", "Wear must be a finite number");
            return Ok(());
        }

        if paint_id == 0 {
            if !(0.0..=1.0).contains(&wear) {
                push_err(errors, "wear", "Wear must be between 0.0 and 1.0");
            }
            return Ok(());
        }

        match index.paints.get(&(expected_kind, defindex, paint_id)) {
            Some(bounds) => {
                if wear < bounds.min_float || wear > bounds.max_float {
                    push_err(
                        errors,
                        "wear",
                        format!(
                            "Wear must be between {} and {} for this finish",
                            bounds.min_float, bounds.max_float
                        ),
                    );
                }
            }
            None => {
                push_err(errors, "paintId", "Paint ID is not valid for this item");
            }
        }
        Ok(())
    }

    async fn get_skins_index(&self) -> Result<Arc<SkinsCatalogIndex>, ValidationFailure> {
        if let Some(cached) = self.skins_cache.get(&()).await {
            return Ok(cached);
        }
        let bytes = self
            .cs2_catalog
            .get_category_raw_bytes(Cs2Language::En, Cs2Category::Skins, false)
            .await
            .map_err(|_| ValidationFailure::CatalogUnavailable)?;
        let items: Vec<RawSkinItem> =
            sonic_rs::from_slice(&bytes).map_err(|_| ValidationFailure::CatalogUnavailable)?;

        let mut index = SkinsCatalogIndex::default();
        for item in items {
            let Some(defindex) = item.weapon.and_then(|w| w.weapon_id) else {
                continue;
            };
            let cat_id: String = item.category.and_then(|c| c.id).unwrap_or_default();
            let kind = classify_skin_kind(defindex, &cat_id);
            index.kinds.insert(defindex, kind);

            let paint_id = match item.paint_index.as_deref() {
                Some(raw) => match raw.trim().parse::<u32>() {
                    Ok(val) => val,
                    Err(_) => continue,
                },
                None => 0,
            };
            let min_float = match item.min_float {
                Some(v) => v.clamp(0.0, 1.0),
                None => 0.0,
            };
            let max_float = match item.max_float {
                Some(v) => v.clamp(min_float, 1.0),
                None => 1.0,
            };
            index.paints.insert(
                (kind, defindex, paint_id),
                FloatBounds {
                    min_float,
                    max_float,
                },
            );
        }

        let arc = Arc::new(index);
        self.skins_cache.insert((), Arc::clone(&arc)).await;
        Ok(arc)
    }

    async fn get_agents_index(&self) -> Result<Arc<HashMap<u32, LoadoutTeam>>, ValidationFailure> {
        if let Some(cached) = self.agents_cache.get(&()).await {
            return Ok(cached);
        }
        let bytes = self
            .cs2_catalog
            .get_category_raw_bytes(Cs2Language::En, Cs2Category::Agents, false)
            .await
            .map_err(|_| ValidationFailure::CatalogUnavailable)?;
        let items: Vec<RawAgentItem> =
            sonic_rs::from_slice(&bytes).map_err(|_| ValidationFailure::CatalogUnavailable)?;

        let mut map = HashMap::with_capacity(items.len());
        for item in items {
            let Some(defindex) = extract_numeric_id(&item.id, item.def_index.as_ref()) else {
                continue;
            };
            let Some(team) = item.team.and_then(|t| parse_agent_team(t.id.as_ref())) else {
                continue;
            };
            map.insert(defindex, team);
        }

        let arc = Arc::new(map);
        self.agents_cache.insert((), Arc::clone(&arc)).await;
        Ok(arc)
    }

    async fn get_id_set(
        &self,
        category: Cs2Category,
        cache: &Cache<(), Arc<HashSet<u32>>>,
    ) -> Result<Arc<HashSet<u32>>, ValidationFailure> {
        if let Some(cached) = cache.get(&()).await {
            return Ok(cached);
        }
        let bytes = self
            .cs2_catalog
            .get_category_raw_bytes(Cs2Language::En, category, false)
            .await
            .map_err(|_| ValidationFailure::CatalogUnavailable)?;
        let items: Vec<RawGenericIdItem> =
            sonic_rs::from_slice(&bytes).map_err(|_| ValidationFailure::CatalogUnavailable)?;

        let mut set = HashSet::with_capacity(items.len());
        for item in items {
            if let Some(id) = extract_numeric_id(&item.id, item.def_index.as_ref()) {
                set.insert(id);
            }
        }

        let arc = Arc::new(set);
        cache.insert((), Arc::clone(&arc)).await;
        Ok(arc)
    }
}

fn classify_skin_kind(defindex: u16, category_id: &str) -> SkinKind {
    if category_id == "sfui_invpanel_filter_melee"
        || defindex == 42
        || defindex == 59
        || (500..600).contains(&defindex)
    {
        return SkinKind::Knife;
    }
    if category_id == "sfui_invpanel_filter_gloves" || defindex == 4725 || defindex > 5000 {
        return SkinKind::Glove;
    }
    SkinKind::Weapon
}

fn parse_agent_team(raw: Option<&serde_json::Value>) -> Option<LoadoutTeam> {
    match raw {
        Some(serde_json::Value::Number(num)) => match num.as_u64() {
            Some(2) => Some(LoadoutTeam::T),
            Some(3) => Some(LoadoutTeam::Ct),
            _ => None,
        },
        Some(serde_json::Value::String(s)) => {
            let lower = s.trim().to_ascii_lowercase();
            if lower == "terrorists" || lower == "t" || lower == "2" {
                Some(LoadoutTeam::T)
            } else if lower == "counter-terrorists" || lower == "ct" || lower == "3" {
                Some(LoadoutTeam::Ct)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn extract_numeric_id(id: &str, def_index: Option<&serde_json::Value>) -> Option<u32> {
    if let Some(val) = def_index {
        match val {
            serde_json::Value::Number(n) => {
                if let Some(parsed) = n.as_u64().and_then(|v| u32::try_from(v).ok())
                    && parsed > 0
                {
                    return Some(parsed);
                }
            }
            serde_json::Value::String(s) => {
                if let Ok(parsed) = s.trim().parse::<u32>()
                    && parsed > 0
                {
                    return Some(parsed);
                }
            }
            _ => {}
        }
    }

    let suffix = id.rsplit('-').next().unwrap_or(id);
    let digits: String = suffix.chars().take_while(char::is_ascii_digit).collect();
    digits.parse::<u32>().ok().filter(|&v| v > 0)
}

fn validate_nametag(raw: Option<&str>, errors: &mut Vec<ApiFieldError>) -> Option<String> {
    let trimmed = raw.map(str::trim).filter(|s| !s.is_empty())?;
    if trimmed.len() > 25 {
        push_err(errors, "nametag", "Name tag must be at most 25 characters");
        return None;
    }
    if !trimmed.chars().all(is_allowed_nametag_char) {
        push_err(
            errors,
            "nametag",
            "Name tag contains unsupported characters",
        );
        return None;
    }
    Some(trimmed.to_owned())
}

const fn is_allowed_nametag_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric()
        || matches!(
            ch,
            '`' | '!'
                | '@'
                | '#'
                | '$'
                | '%'
                | '^'
                | '&'
                | '*'
                | '('
                | ')'
                | '-'
                | '='
                | '+'
                | '{'
                | '}'
                | '['
                | ']'
                | '/'
                | '|'
                | '\\'
                | ','
                | '.'
                | '?'
                | ':'
                | ';'
                | '\''
                | '_'
                | ' '
        )
}

fn push_err(errors: &mut Vec<ApiFieldError>, field: impl Into<String>, message: impl Into<String>) {
    errors.push(ApiFieldError {
        field: field.into(),
        message: message.into(),
        code: None,
    });
}

fn finish_errors(errors: Vec<ApiFieldError>) -> Result<(), ValidationFailure> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(ValidationFailure::Fields(errors))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_weapons_knives_gloves() {
        assert_eq!(
            classify_skin_kind(7, "csgo_inventory_weapon_category_rifles"),
            SkinKind::Weapon
        );
        assert_eq!(
            classify_skin_kind(31, "loadoutslot_equipment"),
            SkinKind::Weapon
        );
        assert_eq!(
            classify_skin_kind(507, "sfui_invpanel_filter_melee"),
            SkinKind::Knife
        );
        assert_eq!(
            classify_skin_kind(4725, "sfui_invpanel_filter_gloves"),
            SkinKind::Glove
        );
        assert_eq!(
            classify_skin_kind(5030, "sfui_invpanel_filter_gloves"),
            SkinKind::Glove
        );
    }

    #[test]
    fn extracts_numeric_ids_from_catalog_entries() {
        assert_eq!(extract_numeric_id("agent-4613", None), Some(4613));
        assert_eq!(extract_numeric_id("music_kit-112_st", None), Some(112));
        assert_eq!(extract_numeric_id("sticker-7134_0", None), Some(7134));
        let def = serde_json::json!("5602");
        assert_eq!(extract_numeric_id("agent-x", Some(&def)), Some(5602));
    }

    #[test]
    fn validates_nametag_characters_and_length() {
        let mut errs = Vec::new();
        assert_eq!(
            validate_nametag(Some("  AK-47 | Gold "), &mut errs),
            Some(String::from("AK-47 | Gold"))
        );
        assert!(errs.is_empty());

        let mut errs = Vec::new();
        assert_eq!(validate_nametag(Some("   "), &mut errs), None);
        assert!(errs.is_empty());

        let mut errs = Vec::new();
        assert_eq!(
            validate_nametag(Some("DuChama | Printstream 123"), &mut errs),
            Some(String::from("DuChama | Printstream 123"))
        );
        assert!(errs.is_empty());

        let mut errs = Vec::new();
        assert_eq!(
            validate_nametag(Some("12345678901234567890123456"), &mut errs),
            None
        );
        assert_eq!(errs.len(), 1);

        let mut errs = Vec::new();
        assert_eq!(validate_nametag(Some("Bad😀Tag"), &mut errs), None);
        assert_eq!(errs.len(), 1);
    }
}
