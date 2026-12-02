use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use moka::future::Cache;
use reqwest::Client;
use sqlx::MySqlPool;

use crate::features::discord::service::DiscordService;
use crate::features::player_sync::dto::{ServerPlayerResponse, format_temporary_name};
use crate::features::player_sync::image_norm::{
    NormalizedAvatar, load_fallback_avatars, normalize_to_64_rgb_png, select_fallback_index,
};
use crate::features::player_sync::repo;
use crate::infra::redis::RedisStore;

const AVATAR_CACHE_KEY_PREFIX: &str = "player:avatar:v1:";
const DISCORD_AVATAR_FETCH_MAX_BYTES: usize = 5 * 1024 * 1024;
const DISCORD_AVATAR_FETCH_TIMEOUT_SECS: u64 = 5;

#[derive(Clone)]
pub struct PlayerSyncService {
    db: MySqlPool,
    discord: DiscordService,
    redis: RedisStore,
    http: Client,
    avatar_cache: Cache<String, NormalizedAvatar>,
    avatar_ttl_secs: u64,
    fallback_avatars: Arc<Vec<NormalizedAvatar>>,
}

impl PlayerSyncService {
    pub fn new(
        db: MySqlPool,
        discord: DiscordService,
        redis: RedisStore,
        http: Client,
        fallback_dir: &Path,
        avatar_ttl_secs: u64,
        l1_max_capacity: u64,
    ) -> Self {
        let ttl = avatar_ttl_secs.max(1);
        let avatar_cache = Cache::builder()
            .max_capacity(l1_max_capacity.max(1))
            .time_to_live(Duration::from_secs(ttl))
            .build();
        let fallback_avatars = Arc::new(load_fallback_avatars(fallback_dir));

        if fallback_avatars.is_empty() {
            tracing::warn!(
                dir = %fallback_dir.display(),
                "No fallback PNG avatars loaded"
            );
        } else {
            tracing::info!(
                count = fallback_avatars.len(),
                dir = %fallback_dir.display(),
                "Loaded pre-compressed fallback player avatars"
            );
        }

        Self {
            db,
            discord,
            redis,
            http,
            avatar_cache,
            avatar_ttl_secs: ttl,
            fallback_avatars,
        }
    }

    pub async fn get_player_sync(
        &self,
        steam_id64: &str,
        base_url: &str,
    ) -> Result<ServerPlayerResponse, sqlx::Error> {
        let row = repo::find_player_by_steam_id64(&self.db, steam_id64).await?;
        let temporary_name = format_temporary_name(steam_id64);

        let Some(player) = row else {
            return Ok(ServerPlayerResponse {
                has_registered: false,
                display_username: None,
                temporary_name,
                avatar: None,
            });
        };

        let display_username = player
            .display_username
            .map(|val| val.trim().to_owned())
            .filter(|val| !val.is_empty());
        let trimmed_base = base_url.trim_end_matches('/');

        Ok(ServerPlayerResponse {
            has_registered: true,
            display_username,
            temporary_name,
            avatar: Some(format!(
                "{trimmed_base}/server/players/avatar/{steam_id64}.png"
            )),
        })
    }

    pub fn get_fallback_avatar(&self, slot: u32) -> Option<NormalizedAvatar> {
        let idx = select_fallback_index(slot, self.fallback_avatars.len())?;
        self.fallback_avatars.get(idx).cloned()
    }

    pub async fn get_player_avatar(
        &self,
        steam_id64: &str,
    ) -> Result<Option<NormalizedAvatar>, sqlx::Error> {
        if let Some(cached) = self.avatar_cache.get(steam_id64).await {
            return Ok(Some(cached));
        }

        let redis_key = format!("{AVATAR_CACHE_KEY_PREFIX}{steam_id64}");
        if let Some(raw_cached) = self.redis.get_raw(&redis_key).await
            && let Some(decoded) = decode_redis_avatar(&raw_cached)
        {
            self.avatar_cache
                .insert(steam_id64.to_owned(), decoded.clone())
                .await;
            return Ok(Some(decoded));
        }

        let Some(row) = repo::find_player_by_steam_id64(&self.db, steam_id64).await? else {
            return Ok(None);
        };

        let resolved = match row.discord_id {
            Some(discord_id) => self.fetch_and_normalize_discord_avatar(&discord_id).await,
            None => self.fallback_avatars.first().cloned(),
        };

        let Some(avatar) = resolved else {
            return Ok(None);
        };

        self.avatar_cache
            .insert(steam_id64.to_owned(), avatar.clone())
            .await;
        if let Ok(ttl_secs) = i64::try_from(self.avatar_ttl_secs) {
            self.redis
                .set_raw(&redis_key, &encode_redis_avatar(&avatar), ttl_secs)
                .await;
        }

        Ok(Some(avatar))
    }

    async fn fetch_and_normalize_discord_avatar(
        &self,
        discord_id: &str,
    ) -> Option<NormalizedAvatar> {
        let Ok(avatar_data) = self
            .discord
            .get_avatar_data(discord_id, "https://discord.com")
            .await
        else {
            return self.fallback_avatars.first().cloned();
        };

        if avatar_data.hash.is_none() {
            return self.fallback_avatars.first().cloned();
        }

        let Some(cdn_url) = to_static_discord_cdn_url(&avatar_data.url) else {
            return self.fallback_avatars.first().cloned();
        };

        let Some(raw_bytes) = self.download_limited(&cdn_url).await else {
            return self.fallback_avatars.first().cloned();
        };

        let normalized = tokio::task::spawn_blocking(move || normalize_to_64_rgb_png(&raw_bytes))
            .await
            .ok()
            .and_then(Result::ok);

        match normalized {
            Some(png_bytes) => Some(NormalizedAvatar::from_png_bytes(png_bytes, "discord")),
            None => self.fallback_avatars.first().cloned(),
        }
    }

    async fn download_limited(&self, url: &str) -> Option<Vec<u8>> {
        let mut response = self
            .http
            .get(url)
            .timeout(Duration::from_secs(DISCORD_AVATAR_FETCH_TIMEOUT_SECS))
            .send()
            .await
            .ok()?;

        if !response.status().is_success() {
            return None;
        }

        let max_len = u64::try_from(DISCORD_AVATAR_FETCH_MAX_BYTES).ok()?;
        if response
            .content_length()
            .is_some_and(|declared| declared > max_len)
        {
            return None;
        }

        let mut bytes = Vec::with_capacity(32 * 1024);
        while let Ok(Some(chunk)) = response.chunk().await {
            if bytes.len().saturating_add(chunk.len()) > DISCORD_AVATAR_FETCH_MAX_BYTES {
                return None;
            }
            bytes.extend_from_slice(&chunk);
        }
        Some(bytes)
    }
}

fn to_static_discord_cdn_url(raw_url: &str) -> Option<String> {
    let trimmed = raw_url.trim();
    let rest = trimmed.strip_prefix("https://cdn.discordapp.com/")?;
    if !rest.starts_with("avatars/") {
        return None;
    }
    let path_only = rest.split(['?', '#']).next()?;
    let without_ext = path_only
        .strip_suffix(".gif")
        .or_else(|| path_only.strip_suffix(".png"))
        .or_else(|| path_only.strip_suffix(".webp"))
        .or_else(|| path_only.strip_suffix(".jpg"))
        .or_else(|| path_only.strip_suffix(".jpeg"))?;
    Some(format!(
        "https://cdn.discordapp.com/{without_ext}.png?size=128"
    ))
}

fn encode_redis_avatar(avatar: &NormalizedAvatar) -> String {
    let prefix = if avatar.source == "discord" { 'd' } else { 'f' };
    format!("{prefix}:{}", hex::encode(&avatar.bytes))
}

fn decode_redis_avatar(raw: &str) -> Option<NormalizedAvatar> {
    let (prefix, hex_data) = raw.split_once(':')?;
    let source = match prefix {
        "d" => "discord",
        "f" => "default",
        _ => return None,
    };
    let bytes = hex::decode(hex_data).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(NormalizedAvatar::from_png_bytes(bytes, source))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::player_sync::dto::{AvatarTarget, parse_avatar_target};
    use crate::features::player_sync::image_norm::AVATAR_HEIGHT;
    use crate::features::player_sync::image_norm::AVATAR_WIDTH;

    #[test]
    fn temporary_name_formats_last_10_digits_of_steam_id64() {
        assert_eq!(
            format_temporary_name("76561199801916052"),
            "[7MC] - 9801916052"
        );
        assert_eq!(format_temporary_name("12345"), "[7MC] - 12345");
    }

    #[test]
    fn avatar_target_distinguishes_slots_1_to_64_and_steam_ids() {
        assert_eq!(parse_avatar_target("1"), Ok(AvatarTarget::FallbackSlot(1)));
        assert_eq!(
            parse_avatar_target("1.png"),
            Ok(AvatarTarget::FallbackSlot(1))
        );
        assert_eq!(
            parse_avatar_target("16.PNG"),
            Ok(AvatarTarget::FallbackSlot(16))
        );
        assert_eq!(
            parse_avatar_target("64.png"),
            Ok(AvatarTarget::FallbackSlot(64))
        );
        assert!(parse_avatar_target("0.png").is_err());
        assert!(parse_avatar_target("65.png").is_err());
        assert_eq!(
            parse_avatar_target("76561199801916052.png"),
            Ok(AvatarTarget::SteamId64(String::from("76561199801916052")))
        );
        assert_eq!(
            parse_avatar_target("76561199801916052"),
            Ok(AvatarTarget::SteamId64(String::from("76561199801916052")))
        );
    }

    #[test]
    fn fallback_slot_loops_cleanly_after_available_count() {
        assert_eq!(select_fallback_index(1, 15), Some(0));
        assert_eq!(select_fallback_index(15, 15), Some(14));
        assert_eq!(select_fallback_index(16, 15), Some(0));
        assert_eq!(select_fallback_index(30, 15), Some(14));
        assert_eq!(select_fallback_index(64, 15), Some(3));
        assert_eq!(select_fallback_index(0, 15), None);
        assert_eq!(select_fallback_index(1, 0), None);
    }

    #[test]
    fn normalize_to_64_rgb_png_matches_default_png_spec() {
        let src = image::DynamicImage::new_rgba8(256, 256);
        let mut raw_png = Vec::new();
        src.write_to(
            &mut std::io::Cursor::new(&mut raw_png),
            image::ImageFormat::Png,
        )
        .unwrap();

        let normalized = normalize_to_64_rgb_png(&raw_png).unwrap();
        assert_eq!(
            &normalized[33..54],
            &crate::features::player_sync::image_norm::PHYS_96DPI_CHUNK
        );
        let decoded = image::load_from_memory(&normalized).unwrap();
        assert_eq!(decoded.width(), AVATAR_WIDTH);
        assert_eq!(decoded.height(), AVATAR_HEIGHT);
        assert_eq!(decoded.color(), image::ColorType::Rgb8);
    }

    #[test]
    fn static_discord_cdn_url_rewrites_animated_or_oversized_avatars() {
        assert_eq!(
            to_static_discord_cdn_url(
                "https://cdn.discordapp.com/avatars/1263398676345393204/a_abc123.gif?size=4096"
            ),
            Some(String::from(
                "https://cdn.discordapp.com/avatars/1263398676345393204/a_abc123.png?size=128"
            ))
        );
        assert_eq!(
            to_static_discord_cdn_url("https://evil.example.com/avatars/1/a.png"),
            None
        );
    }
}
