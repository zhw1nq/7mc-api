const MAX_INPUT_LENGTH: usize = 128;

pub fn is_safe_asset_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= 128
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

pub fn resolve_discord_user_id(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_INPUT_LENGTH {
        return None;
    }

    let bytes = trimmed.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() {
        if bytes[idx].is_ascii_digit() {
            let start = idx;
            while idx < bytes.len() && bytes[idx].is_ascii_digit() {
                idx += 1;
            }
            let len = idx - start;
            if (17..=20).contains(&len) {
                return Some(trimmed[start..idx].to_owned());
            }
        } else {
            idx += 1;
        }
    }

    None
}

pub fn format_discord_avatar_url(
    cdn_base_url: &str,
    user_id: &str,
    avatar_hash: Option<&str>,
) -> String {
    let base = cdn_base_url.trim_end_matches('/');
    if let Some(hash) = avatar_hash.filter(|val| is_safe_asset_segment(val)) {
        let ext = if hash.starts_with("a_") { "gif" } else { "png" };
        format!("{base}/avatars/{user_id}/{hash}.{ext}?size=4096")
    } else {
        let parsed_id = user_id.parse::<u64>().unwrap_or(0);
        let default_index = (parsed_id >> 22) % 5;
        format!("{base}/embed/avatars/{default_index}.png")
    }
}

pub fn format_discord_banner_url(
    cdn_base_url: &str,
    user_id: &str,
    banner_hash: Option<&str>,
) -> Option<String> {
    let hash = banner_hash.filter(|val| is_safe_asset_segment(val))?;
    let base = cdn_base_url.trim_end_matches('/');
    let ext = if hash.starts_with("a_") { "gif" } else { "png" };
    Some(format!("{base}/banners/{user_id}/{hash}.{ext}?size=4096"))
}

pub fn format_discord_clan_badge_url(
    cdn_base_url: &str,
    identity_guild_id: Option<&str>,
    badge_hash: Option<&str>,
) -> Option<String> {
    let guild_id = identity_guild_id.filter(|val| is_safe_asset_segment(val))?;
    let hash = badge_hash.filter(|val| is_safe_asset_segment(val))?;
    let base = cdn_base_url.trim_end_matches('/');
    Some(format!("{base}/clan-badges/{guild_id}/{hash}.png"))
}

pub fn format_discord_badge_icon_url(cdn_base_url: &str, icon: &str) -> String {
    if !is_safe_asset_segment(icon) {
        return String::new();
    }
    let base = cdn_base_url.trim_end_matches('/');
    format!("{base}/badge-icons/{icon}.png")
}

pub fn format_discord_nameplate_asset_urls(cdn_base_url: &str, sku_id: &str) -> (String, String) {
    (
        format_collectible_shop_asset(cdn_base_url, sku_id, "static"),
        format_collectible_shop_asset(cdn_base_url, sku_id, "video"),
    )
}

pub fn format_discord_decoration_asset_urls(cdn_base_url: &str, sku_id: &str) -> (String, String) {
    (
        format_collectible_shop_asset(cdn_base_url, sku_id, "static"),
        format_collectible_shop_asset(cdn_base_url, sku_id, "animated"),
    )
}

fn format_collectible_shop_asset(cdn_base_url: &str, sku_id: &str, variant: &str) -> String {
    let base = cdn_base_url.trim_end_matches('/');
    let safe_sku: String = sku_id
        .bytes()
        .filter(|byte| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-')
        .map(char::from)
        .collect();
    format!("{base}/media/v1/collectibles-shop/{safe_sku}/{variant}")
}

#[cfg(test)]
mod tests {
    use super::{
        format_discord_avatar_url, format_discord_banner_url, format_discord_clan_badge_url,
        resolve_discord_user_id,
    };

    #[test]
    fn resolves_snowflake_from_raw_and_url() {
        assert_eq!(
            resolve_discord_user_id("1263398676345393204").as_deref(),
            Some("1263398676345393204")
        );
        assert_eq!(
            resolve_discord_user_id("https://discord.com/users/1263398676345393204").as_deref(),
            Some("1263398676345393204")
        );
        assert_eq!(resolve_discord_user_id("not-an-id"), None);
        assert_eq!(resolve_discord_user_id("123456"), None);
    }

    #[test]
    fn formats_cdn_urls() {
        assert_eq!(
            format_discord_avatar_url(
                "https://cdn.discordapp.com",
                "1263398676345393204",
                Some("a_abc")
            ),
            "https://cdn.discordapp.com/avatars/1263398676345393204/a_abc.gif?size=4096"
        );
        assert_eq!(
            format_discord_banner_url("https://cdn.discordapp.com", "1263398676345393204", None),
            None
        );
        assert_eq!(
            format_discord_clan_badge_url(
                "https://cdn.discordapp.com",
                Some("100"),
                Some("badgehash"),
            )
            .as_deref(),
            Some("https://cdn.discordapp.com/clan-badges/100/badgehash.png")
        );
    }
}
