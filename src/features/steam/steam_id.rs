use std::future::Future;

use crate::features::steam::cs2_code::{compute_cs2_friend_code, resolve_cs2_friend_code};
use crate::features::steam::dto::SteamIdentitiesData;

pub const BASE_STEAM64: u64 = 76_561_197_960_265_728;
const MAX_INPUT_LENGTH: usize = 128;

pub fn extract_vanity_url(profile_url: &str) -> Option<String> {
    let lower = profile_url.to_ascii_lowercase();
    let idx = lower.find("/id/")?;
    let after = &profile_url[idx + 4..];
    let end = after.find(['/', '?', '#']).unwrap_or(after.len());
    let slug = &after[..end];
    if slug.is_empty() {
        None
    } else {
        Some(slug.to_owned())
    }
}

pub fn extract_steam_id64_from_profile_url(input: &str) -> Option<String> {
    let lower = input.to_ascii_lowercase();
    let idx = lower.find("/profiles/")?;
    let after = &input[idx + 10..];
    let candidate: String = after.chars().take_while(char::is_ascii_digit).collect();
    if is_steam_id64(&candidate) {
        Some(candidate)
    } else {
        None
    }
}

pub fn is_steam_id64(input: &str) -> bool {
    input.len() == 17 && input.starts_with("7656119") && input.bytes().all(|b| b.is_ascii_digit())
}

pub fn compute_steam_identities(
    steam_id64: &str,
    profile_url: Option<&str>,
    community_base_url: &str,
) -> SteamIdentitiesData {
    let steam_u64 = steam_id64.parse::<u64>().unwrap_or(BASE_STEAM64);
    let account_id = steam_u64.saturating_sub(BASE_STEAM64);
    let auth_server = account_id % 2;
    let account_number = account_id / 2;

    let clean_base = community_base_url.trim_end_matches('/');
    let full_profile_url = match profile_url {
        Some(url) if !url.is_empty() => url.to_owned(),
        _ => format!("{clean_base}/profiles/{steam_id64}"),
    };
    let vanity_url = extract_vanity_url(&full_profile_url);
    let friend_code = account_id.to_string();
    let cs2_friend_code = compute_cs2_friend_code(steam_id64);

    SteamIdentitiesData {
        steam_id64: steam_id64.to_owned(),
        account_id,
        friend_code,
        cs2_friend_code,
        steam_id2: format!("STEAM_0:{auth_server}:{account_number}"),
        steam_id3: format!("[U:1:{account_id}]"),
        vanity_url,
        profile_url: full_profile_url,
    }
}

pub async fn resolve_steam_id64<F, Fut>(input: &str, vanity_resolver: F) -> Option<String>
where
    F: FnOnce(String) -> Fut,
    Fut: Future<Output = Option<String>>,
{
    if input.is_empty() || input.len() > MAX_INPUT_LENGTH {
        return None;
    }

    let mut cleaned = input.trim().trim_end_matches('/').to_owned();

    if let Some(steam_id) = extract_steam_id64_from_profile_url(&cleaned) {
        return Some(steam_id);
    }

    if let Some(vanity) = extract_vanity_url(&cleaned) {
        cleaned = vanity;
    }

    if is_steam_id64(&cleaned) {
        return Some(cleaned);
    }

    if let Some(resolved) = resolve_cs2_friend_code(&cleaned) {
        return Some(resolved);
    }

    if !cleaned.is_empty()
        && cleaned.len() <= 10
        && cleaned.bytes().all(|b| b.is_ascii_digit())
        && let Ok(account_id) = cleaned.parse::<u64>()
    {
        return Some((BASE_STEAM64 + account_id).to_string());
    }

    if let Some(steam_id) = parse_steam_id2(&cleaned) {
        return Some(steam_id);
    }

    if let Some(steam_id) = parse_steam_id3(&cleaned) {
        return Some(steam_id);
    }

    vanity_resolver(cleaned).await
}

fn parse_steam_id2(input: &str) -> Option<String> {
    let upper = input.to_ascii_uppercase();
    let rest = upper.strip_prefix("STEAM_")?;
    let mut parts = rest.split(':');
    let universe = parts.next()?;
    let auth_str = parts.next()?;
    let account_str = parts.next()?;
    if parts.next().is_some() {
        return None;
    }

    if universe.len() != 1 || !matches!(universe.as_bytes()[0], b'0'..=b'5') {
        return None;
    }
    let auth_server: u64 = match auth_str {
        "0" => 0,
        "1" => 1,
        _ => return None,
    };
    if account_str.is_empty() || !account_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let account_number = account_str.parse::<u64>().ok()?;
    let steam64 =
        BASE_STEAM64.checked_add(account_number.checked_mul(2)?.checked_add(auth_server)?)?;
    Some(steam64.to_string())
}

fn parse_steam_id3(input: &str) -> Option<String> {
    let upper = input.to_ascii_uppercase();
    let inner = if upper.starts_with('[') && upper.ends_with(']') {
        &upper[1..upper.len() - 1]
    } else {
        upper.as_str()
    };
    let rest = inner.strip_prefix("U:1:")?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let account_id = rest.parse::<u64>().ok()?;
    let steam64 = BASE_STEAM64.checked_add(account_id)?;
    Some(steam64.to_string())
}

#[cfg(test)]
mod tests {
    use super::{compute_steam_identities, extract_vanity_url, resolve_steam_id64};
    use crate::features::steam::cs2_code::compute_cs2_friend_code;

    const SAMPLE_STEAM_ID64: &str = "76561198028175941";
    const SAMPLE_ACCOUNT_ID: u64 = 67_910_213;

    async fn noop_resolver(_: String) -> Option<String> {
        None
    }

    #[test]
    fn extracts_vanity_url() {
        assert_eq!(
            extract_vanity_url("https://steamcommunity.com/id/sitedev-buysoftware/").as_deref(),
            Some("sitedev-buysoftware")
        );
        assert_eq!(
            extract_vanity_url("https://steamcommunity.com/profiles/76561198028175941"),
            None
        );
    }

    #[test]
    fn computes_complete_identities() {
        let identities =
            compute_steam_identities(SAMPLE_STEAM_ID64, None, "https://steamcommunity.com");
        assert_eq!(identities.steam_id64, SAMPLE_STEAM_ID64);
        assert_eq!(identities.account_id, SAMPLE_ACCOUNT_ID);
        assert_eq!(identities.friend_code, SAMPLE_ACCOUNT_ID.to_string());
        assert_eq!(identities.steam_id2, "STEAM_0:1:33955106");
        assert_eq!(identities.steam_id3, format!("[U:1:{SAMPLE_ACCOUNT_ID}]"));
        assert_ne!(identities.cs2_friend_code, "");
    }

    #[tokio::test]
    async fn resolves_all_seven_identifier_formats() {
        assert_eq!(
            resolve_steam_id64(SAMPLE_STEAM_ID64, noop_resolver)
                .await
                .as_deref(),
            Some(SAMPLE_STEAM_ID64)
        );
        assert_eq!(
            resolve_steam_id64(
                &format!("https://steamcommunity.com/profiles/{SAMPLE_STEAM_ID64}/"),
                noop_resolver
            )
            .await
            .as_deref(),
            Some(SAMPLE_STEAM_ID64)
        );
        assert_eq!(
            resolve_steam_id64(&SAMPLE_ACCOUNT_ID.to_string(), noop_resolver)
                .await
                .as_deref(),
            Some(SAMPLE_STEAM_ID64)
        );
        assert_eq!(
            resolve_steam_id64("STEAM_0:1:33955106", noop_resolver)
                .await
                .as_deref(),
            Some(SAMPLE_STEAM_ID64)
        );
        assert_eq!(
            resolve_steam_id64(&format!("[U:1:{SAMPLE_ACCOUNT_ID}]"), noop_resolver)
                .await
                .as_deref(),
            Some(SAMPLE_STEAM_ID64)
        );
        assert_eq!(
            resolve_steam_id64(&format!("U:1:{SAMPLE_ACCOUNT_ID}"), noop_resolver)
                .await
                .as_deref(),
            Some(SAMPLE_STEAM_ID64)
        );

        let cs2_code = compute_cs2_friend_code(SAMPLE_STEAM_ID64);
        assert_eq!(
            resolve_steam_id64(&cs2_code, noop_resolver)
                .await
                .as_deref(),
            Some(SAMPLE_STEAM_ID64)
        );

        let vanity_resolved = resolve_steam_id64("sitedev", |slug| async move {
            if slug == "sitedev" {
                Some(String::from(SAMPLE_STEAM_ID64))
            } else {
                None
            }
        })
        .await;
        assert_eq!(vanity_resolved.as_deref(), Some(SAMPLE_STEAM_ID64));

        assert_eq!(resolve_steam_id64("", noop_resolver).await, None);
        assert_eq!(
            resolve_steam_id64(&"a".repeat(200), noop_resolver).await,
            None
        );
    }
}
