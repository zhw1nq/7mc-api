use std::collections::HashMap;
use std::fs;

fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");

    let manifest = fs::read_to_string("Cargo.toml").expect("failed to read Cargo.toml");
    let app_meta = parse_metadata_section(&manifest, "[package.metadata.app]");

    let community = require_key(&app_meta, "community", "app");
    let short_name = require_key(&app_meta, "short_name", "app");
    let development = require_key(&app_meta, "development", "app");
    let build = require_key(&app_meta, "build", "app");
    let dev_env = require_key(&app_meta, "dev_env", "app");
    let prod_env = require_key(&app_meta, "prod_env", "app");

    let profile = std::env::var("PROFILE").expect("PROFILE env var missing");
    let default_env = if profile == "release" {
        prod_env
    } else {
        dev_env
    };

    println!("cargo:rustc-env=APP_COMMUNITY={community}");
    println!("cargo:rustc-env=APP_SHORT_NAME={short_name}");
    println!("cargo:rustc-env=APP_DEVELOPMENT={development}");
    println!("cargo:rustc-env=APP_BUILD={build}");
    println!("cargo:rustc-env=APP_DEV_ENV={dev_env}");
    println!("cargo:rustc-env=APP_PROD_ENV={prod_env}");
    println!("cargo:rustc-env=APP_DEFAULT_ENV={default_env}");

    emit_all_service_metadata(&manifest);
}

fn emit_all_service_metadata(manifest: &str) {
    emit_metadata_mappings(
        manifest,
        "steam",
        &[
            ("api_base_url", "STEAM_API_BASE_URL"),
            ("community_base_url", "STEAM_COMMUNITY_BASE_URL"),
            ("default_avatar_hash", "STEAM_DEFAULT_AVATAR_HASH"),
            ("local_concurrency", "STEAM_LOCAL_CONCURRENCY"),
            ("global_concurrency", "STEAM_GLOBAL_CONCURRENCY"),
            ("semaphore_ttl_secs", "STEAM_SEMAPHORE_TTL_SECS"),
            ("request_timeout_ms", "STEAM_REQUEST_TIMEOUT_MS"),
            ("max_retries", "STEAM_MAX_RETRIES"),
            ("retry_base_delay_ms", "STEAM_RETRY_BASE_DELAY_MS"),
            (
                "circuit_breaker_threshold",
                "STEAM_CIRCUIT_BREAKER_THRESHOLD",
            ),
            (
                "circuit_breaker_cooldown_ms",
                "STEAM_CIRCUIT_BREAKER_COOLDOWN_MS",
            ),
        ],
    );

    emit_metadata_mappings(
        manifest,
        "discord",
        &[
            ("api_base_url", "DISCORD_API_BASE_URL"),
            ("cdn_base_url", "DISCORD_CDN_BASE_URL"),
            ("local_concurrency", "DISCORD_LOCAL_CONCURRENCY"),
            ("global_concurrency", "DISCORD_GLOBAL_CONCURRENCY"),
            ("semaphore_ttl_secs", "DISCORD_SEMAPHORE_TTL_SECS"),
            ("request_timeout_ms", "DISCORD_REQUEST_TIMEOUT_MS"),
            ("max_retries", "DISCORD_MAX_RETRIES"),
            ("retry_base_delay_ms", "DISCORD_RETRY_BASE_DELAY_MS"),
            (
                "circuit_breaker_threshold",
                "DISCORD_CIRCUIT_BREAKER_THRESHOLD",
            ),
            (
                "circuit_breaker_cooldown_ms",
                "DISCORD_CIRCUIT_BREAKER_COOLDOWN_MS",
            ),
        ],
    );

    emit_metadata_mappings(
        manifest,
        "faceit",
        &[
            ("api_base_url", "FACEIT_API_BASE_URL"),
            ("local_concurrency", "FACEIT_LOCAL_CONCURRENCY"),
            ("global_concurrency", "FACEIT_GLOBAL_CONCURRENCY"),
            ("semaphore_ttl_secs", "FACEIT_SEMAPHORE_TTL_SECS"),
            ("request_timeout_ms", "FACEIT_REQUEST_TIMEOUT_MS"),
            ("max_retries", "FACEIT_MAX_RETRIES"),
            ("retry_base_delay_ms", "FACEIT_RETRY_BASE_DELAY_MS"),
            (
                "circuit_breaker_threshold",
                "FACEIT_CIRCUIT_BREAKER_THRESHOLD",
            ),
            (
                "circuit_breaker_cooldown_ms",
                "FACEIT_CIRCUIT_BREAKER_COOLDOWN_MS",
            ),
            ("recent_matches_limit", "FACEIT_RECENT_MATCHES_LIMIT"),
        ],
    );

    emit_metadata_mappings(
        manifest,
        "cs2",
        &[
            ("local_concurrency", "CS2_LOCAL_CONCURRENCY"),
            ("request_timeout_ms", "CS2_REQUEST_TIMEOUT_MS"),
            ("max_retries", "CS2_MAX_RETRIES"),
            ("retry_base_delay_ms", "CS2_RETRY_BASE_DELAY_MS"),
            ("circuit_breaker_threshold", "CS2_CIRCUIT_BREAKER_THRESHOLD"),
            (
                "circuit_breaker_cooldown_ms",
                "CS2_CIRCUIT_BREAKER_COOLDOWN_MS",
            ),
        ],
    );

    emit_metadata_mappings(
        manifest,
        "vipcore",
        &[
            ("local_concurrency", "VIPCORE_LOCAL_CONCURRENCY"),
            ("request_timeout_ms", "VIPCORE_REQUEST_TIMEOUT_MS"),
            ("max_retries", "VIPCORE_MAX_RETRIES"),
            ("retry_base_delay_ms", "VIPCORE_RETRY_BASE_DELAY_MS"),
            (
                "circuit_breaker_threshold",
                "VIPCORE_CIRCUIT_BREAKER_THRESHOLD",
            ),
            (
                "circuit_breaker_cooldown_ms",
                "VIPCORE_CIRCUIT_BREAKER_COOLDOWN_MS",
            ),
        ],
    );
}

fn emit_metadata_mappings(manifest: &str, section: &str, mappings: &[(&str, &str)]) {
    let header = format!("[package.metadata.{section}]");
    let meta = parse_metadata_section(manifest, &header);
    for (key, env_name) in mappings {
        let value = require_key(&meta, key, section);
        println!("cargo:rustc-env={env_name}={value}");
    }
}

fn require_key<'a>(map: &'a HashMap<String, String>, key: &str, section: &str) -> &'a str {
    let Some(value) = map.get(key) else {
        panic!("missing [package.metadata.{section}].{key} in Cargo.toml");
    };
    value.as_str()
}

fn parse_metadata_section(content: &str, section: &str) -> HashMap<String, String> {
    let mut values = HashMap::new();
    let mut in_section = false;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            if in_section {
                break;
            }
            in_section = line == section;
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some((key, raw_val)) = line.split_once('=') {
            let trimmed_key = key.trim();
            let trimmed_val = raw_val.trim().trim_matches('"');
            if !trimmed_key.is_empty() && !trimmed_val.is_empty() {
                values.insert(trimmed_key.to_owned(), trimmed_val.to_owned());
            }
        }
    }

    values
}
