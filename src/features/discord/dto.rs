use garde::Validate;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Deserialize, Validate, IntoParams)]
pub struct DiscordLookupParam {
    #[garde(length(min = 1, max = 128))]
    pub identifier: String,
}

#[derive(Debug, Default, Deserialize, Validate, IntoParams)]
pub struct DiscordAvatarQuery {
    #[garde(custom(validate_asset_type))]
    #[serde(rename = "type")]
    pub asset_type: Option<String>,
    #[garde(custom(validate_avatar_format))]
    pub format: Option<String>,
    #[garde(skip)]
    pub json: Option<String>,
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_asset_type(value: &Option<String>, _ctx: &()) -> garde::Result {
    let Some(raw) = value else {
        return Ok(());
    };
    let lower = raw.trim().to_ascii_lowercase();
    if matches!(lower.as_str(), "avatar" | "banner") {
        Ok(())
    } else {
        Err(garde::Error::new("Invalid asset type"))
    }
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn validate_avatar_format(value: &Option<String>, _ctx: &()) -> garde::Result {
    let Some(raw) = value else {
        return Ok(());
    };
    let lower = raw.trim().to_ascii_lowercase();
    if matches!(lower.as_str(), "json" | "image") {
        Ok(())
    } else {
        Err(garde::Error::new("Invalid format option"))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordCollectibleEffectPosition {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordCollectibleEffect {
    pub src: String,
    #[serde(rename = "loop")]
    pub is_loop: bool,
    pub height: u32,
    pub width: u32,
    pub duration: u64,
    pub start: u64,
    pub loop_delay: u64,
    pub position: DiscordCollectibleEffectPosition,
    pub z_index: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordCollectibleProductItem {
    #[serde(rename = "type")]
    pub kind: u32,
    pub sku_id: String,
    pub title: Option<String>,
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accessibility_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animation_type: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub static_frame_src: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnail_preview_src: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reduced_motion_src: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effects: Option<Vec<DiscordCollectibleEffect>>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordCollectibleStyles {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_colors: Option<Vec<u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button_colors: Option<Vec<u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confetti_colors: Option<Vec<u32>>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordCollectibleProduct {
    pub sku_id: String,
    pub name: Option<String>,
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store_listing_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub styles: Option<DiscordCollectibleStyles>,
    pub items: Vec<DiscordCollectibleProductItem>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category_sku_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordClientStatus {
    pub desktop: Option<String>,
    pub mobile: Option<String>,
    pub web: Option<String>,
    pub embedded: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordActivityTimestamps {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordActivityAssets {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub large_image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub large_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small_image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small_text: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordActivityEmoji {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animated: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordActivity {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: u8,
    pub state: Option<String>,
    pub details: Option<String>,
    pub created_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamps: Option<DiscordActivityTimestamps>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assets: Option<DiscordActivityAssets>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emoji: Option<DiscordActivityEmoji>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordPresence {
    pub status: String,
    pub client_status: Option<DiscordClientStatus>,
    pub activities: Vec<DiscordActivity>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordProfileData {
    pub id: String,
    pub username: String,
    pub global_name: Option<String>,
    pub discriminator: String,
    pub legacy_username: Option<String>,
    pub bio: Option<String>,
    pub pronouns: Option<String>,
    pub accent_color: Option<u32>,
    pub banner_color: Option<String>,
    pub flags: u64,
    pub public_flags: u64,
    pub profile_url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordBannerData {
    pub hash: Option<String>,
    pub url: Option<String>,
    pub color: Option<String>,
    pub proxy_url: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordAvatarDecorationAssets {
    #[serde(rename = "static")]
    pub static_url: String,
    pub animated: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordAvatarDecorationData {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    pub assets: Option<DiscordAvatarDecorationAssets>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sku_id: Option<String>,
    pub expires_at: Option<String>,
    pub details: Option<DiscordCollectibleProduct>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordAvatarData {
    pub banner: DiscordBannerData,
    pub hash: Option<String>,
    pub url: String,
    pub proxy_url: String,
    pub decoration: Option<DiscordAvatarDecorationData>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordBadge {
    pub id: String,
    pub description: String,
    pub icon: String,
    pub icon_url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordNameplateAssets {
    #[serde(rename = "static")]
    pub static_url: String,
    pub video: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordNameplateData {
    pub asset: String,
    pub assets: DiscordNameplateAssets,
    pub palette: String,
    pub label: String,
    pub sku_id: String,
    pub expires_at: Option<String>,
    pub details: Option<DiscordCollectibleProduct>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordProfileEffectData {
    pub sku_id: String,
    pub expires_at: Option<String>,
    pub details: Option<DiscordCollectibleProduct>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordCollectibleItem {
    pub sku_id: String,
    #[serde(rename = "type")]
    pub kind: u32,
    pub expires_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordCollectiblesData {
    pub nameplate: Option<DiscordNameplateData>,
    pub profile_effect: Option<DiscordProfileEffectData>,
    pub items: Vec<DiscordCollectibleItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordClanData {
    pub identity_guild_id: String,
    pub identity_enabled: bool,
    pub tag: String,
    pub badge: String,
    pub badge_url: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordPremiumData {
    #[serde(rename = "type")]
    pub kind: u32,
    pub since: Option<String>,
    pub guild_since: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordLookupResult {
    pub presence: DiscordPresence,
    pub profile: DiscordProfileData,
    pub avatar: DiscordAvatarData,
    pub badges: Vec<DiscordBadge>,
    pub collectibles: DiscordCollectiblesData,
    pub clan: Option<DiscordClanData>,
    pub premium: DiscordPremiumData,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BasicDiscordData {
    pub id: String,
    pub username: String,
    pub global_name: Option<String>,
    pub avatar_url: String,
    pub banner_url: Option<String>,
    pub presence_status: String,
    pub profile_url: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordAvatarResponse {
    pub avatar: DiscordAvatarData,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscordGatewayStatus {
    pub connected: bool,
    pub presence_cache_size: u64,
    pub reconnect_attempts: u32,
}
