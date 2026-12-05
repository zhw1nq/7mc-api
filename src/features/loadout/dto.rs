use garde::Validate;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::features::loadout::model::LoadoutTeam;

#[derive(Debug, Deserialize, Validate, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Path)]
pub struct SteamIdParam {
    #[garde(length(min = 17, max = 20))]
    #[serde(rename = "steamId64")]
    pub steam_id64: String,
}

#[derive(Debug, Deserialize, Validate, IntoParams)]
pub struct TeamParam {
    #[garde(length(min = 1, max = 4))]
    pub team: String,
}

#[derive(Debug, Deserialize, Validate, IntoParams)]
pub struct TeamDefindexParam {
    #[garde(length(min = 1, max = 4))]
    pub team: String,
    #[garde(range(min = 1, max = 65535))]
    pub defindex: u16,
}

#[derive(Debug, Deserialize, Validate, IntoParams)]
pub struct TeamSlotParam {
    #[garde(length(min = 1, max = 4))]
    pub team: String,
    #[garde(range(min = 0, max = 4))]
    pub slot: u8,
}

#[derive(Debug, Deserialize, Validate, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct WeaponFilterQuery {
    #[garde(length(min = 1, max = 4))]
    pub team: Option<String>,
    #[garde(range(min = 1, max = 65535))]
    pub defindex: Option<u16>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StickerSlotDto {
    #[garde(range(min = 0, max = 5))]
    pub slot: u8,
    #[garde(range(min = 1))]
    pub sticker_id: u32,
    #[serde(default = "default_sticker_schema")]
    #[garde(skip)]
    pub schema_id: u32,
    #[serde(default)]
    #[garde(skip)]
    pub offset_x: f32,
    #[serde(default)]
    #[garde(skip)]
    pub offset_y: f32,
    #[serde(default)]
    #[garde(range(min = 0.0, max = 1.0))]
    pub wear: f32,
    #[serde(default = "default_sticker_scale")]
    #[garde(range(min = 0.05, max = 5.0))]
    pub scale: f32,
    #[serde(default)]
    #[garde(range(min = -360.0, max = 360.0))]
    pub rotation: f32,
}

const fn default_sticker_schema() -> u32 {
    1337
}

const fn default_sticker_scale() -> f32 {
    1.0
}

#[derive(Clone, Debug, Serialize, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct KeychainDto {
    #[garde(range(min = 1))]
    pub keychain_id: u32,
    #[serde(default)]
    #[garde(skip)]
    pub offset_x: f32,
    #[serde(default)]
    #[garde(skip)]
    pub offset_y: f32,
    #[serde(default)]
    #[garde(skip)]
    pub offset_z: f32,
    #[serde(default)]
    #[garde(skip)]
    pub seed: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WeaponSkinDto {
    pub team: LoadoutTeam,
    pub weapon_defindex: u16,
    pub paint_id: u32,
    pub wear: f64,
    pub seed: u16,
    pub nametag: Option<String>,
    pub stattrak: bool,
    pub stattrak_count: u32,
    pub stickers: Vec<StickerSlotDto>,
    pub keychain: Option<KeychainDto>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct KnifeDto {
    pub team: LoadoutTeam,
    pub knife_defindex: u16,
    pub is_active: bool,
    pub paint_id: u32,
    pub wear: f64,
    pub seed: u16,
    pub nametag: Option<String>,
    pub stattrak: bool,
    pub stattrak_count: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GloveDto {
    pub team: LoadoutTeam,
    pub glove_defindex: u16,
    pub is_active: bool,
    pub paint_id: u32,
    pub wear: f64,
    pub seed: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AgentDto {
    pub team: LoadoutTeam,
    pub agent_defindex: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AgentPatchDto {
    pub team: LoadoutTeam,
    pub slot: u8,
    pub patch_id: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MusicKitDto {
    pub music_kit_id: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PinDto {
    pub pin_id: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GraffitiDto {
    pub graffiti_id: u32,
    pub tint_id: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WeaponSkinsCategoryResponse {
    pub revision: u64,
    pub items: Vec<WeaponSkinDto>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct KnivesCategoryResponse {
    pub revision: u64,
    pub items: Vec<KnifeDto>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GlovesCategoryResponse {
    pub revision: u64,
    pub items: Vec<GloveDto>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AgentsCategoryResponse {
    pub revision: u64,
    pub agents: Vec<AgentDto>,
    pub patches: Vec<AgentPatchDto>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AgentPatchesCategoryResponse {
    pub revision: u64,
    pub items: Vec<AgentPatchDto>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MusicKitCategoryResponse {
    pub revision: u64,
    pub item: Option<MusicKitDto>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PinCategoryResponse {
    pub revision: u64,
    pub item: Option<PinDto>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GraffitiCategoryResponse {
    pub revision: u64,
    pub item: Option<GraffitiDto>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RevisionResponse {
    pub revision: u64,
}

#[derive(Clone, Debug, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpsertWeaponSkinRequest {
    #[garde(skip)]
    pub paint_id: u32,
    #[garde(range(min = 0.0, max = 1.0))]
    pub wear: f64,
    #[garde(range(min = 0, max = 1000))]
    pub seed: u16,
    #[garde(length(max = 25))]
    pub nametag: Option<String>,
    #[garde(skip)]
    pub stattrak: bool,
    #[serde(default)]
    #[garde(skip)]
    pub stattrak_count: Option<u32>,
    #[garde(length(max = 6), dive)]
    pub stickers: Option<Vec<StickerSlotDto>>,
    #[garde(dive)]
    pub keychain: Option<KeychainDto>,
}

#[derive(Clone, Debug, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpsertKnifeRequest {
    #[garde(range(min = 1, max = 65535))]
    pub knife_defindex: u16,
    #[garde(skip)]
    pub paint_id: u32,
    #[garde(range(min = 0.0, max = 1.0))]
    pub wear: f64,
    #[garde(range(min = 0, max = 1000))]
    pub seed: u16,
    #[garde(length(max = 25))]
    pub nametag: Option<String>,
    #[garde(skip)]
    pub stattrak: bool,
    #[serde(default)]
    #[garde(skip)]
    pub stattrak_count: Option<u32>,
}

#[derive(Clone, Debug, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpsertGloveRequest {
    #[garde(range(min = 1, max = 65535))]
    pub glove_defindex: u16,
    #[garde(range(min = 1))]
    pub paint_id: u32,
    #[garde(range(min = 0.0, max = 1.0))]
    pub wear: f64,
    #[garde(range(min = 0, max = 1000))]
    pub seed: u16,
}

#[derive(Clone, Debug, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpsertAgentRequest {
    #[garde(range(min = 1))]
    pub agent_defindex: u32,
}

#[derive(Clone, Debug, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpsertAgentPatchRequest {
    #[garde(skip)]
    pub patch_id: u32,
}

#[derive(Clone, Debug, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpsertMusicKitRequest {
    #[garde(range(min = 1))]
    pub music_kit_id: u32,
}

#[derive(Clone, Debug, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpsertPinRequest {
    #[garde(range(min = 1))]
    pub pin_id: u32,
}

#[derive(Clone, Debug, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpsertGraffitiRequest {
    #[garde(range(min = 1))]
    pub graffiti_id: u32,
    #[garde(range(min = 0, max = 20))]
    pub tint_id: u32,
}

#[derive(Clone, Debug, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StatTrakBatchItem {
    #[garde(length(min = 17, max = 20))]
    pub steam_id64: String,
    #[garde(range(min = 2, max = 3))]
    pub team: u8,
    #[garde(range(min = 1, max = 65535))]
    pub defindex: u16,
    #[garde(range(min = 1, max = 1000))]
    pub delta: u32,
}

#[derive(Clone, Debug, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StatTrakBatchRequest {
    #[garde(length(min = 8, max = 128))]
    pub idempotency_key: String,
    #[garde(length(min = 1, max = 100), dive)]
    pub items: Vec<StatTrakBatchItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StatTrakBatchResponse {
    pub updated: u64,
    pub duplicate: bool,
}
