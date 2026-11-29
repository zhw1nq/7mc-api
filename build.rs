use std::collections::HashMap;
use std::fs;

fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");

    let manifest = fs::read_to_string("Cargo.toml").expect("failed to read Cargo.toml");
    let meta = parse_metadata_section(&manifest, "[package.metadata.app]");

    let community = require_key(&meta, "community");
    let short_name = require_key(&meta, "short_name");
    let dev_env = require_key(&meta, "dev_env");
    let prod_env = require_key(&meta, "prod_env");

    let profile = std::env::var("PROFILE").expect("PROFILE env var missing");
    let default_env = if profile == "release" {
        prod_env
    } else {
        dev_env
    };

    println!("cargo:rustc-env=APP_COMMUNITY={community}");
    println!("cargo:rustc-env=APP_SHORT_NAME={short_name}");
    println!("cargo:rustc-env=APP_DEV_ENV={dev_env}");
    println!("cargo:rustc-env=APP_PROD_ENV={prod_env}");
    println!("cargo:rustc-env=APP_DEFAULT_ENV={default_env}");
}

fn require_key<'a>(map: &'a HashMap<String, String>, key: &str) -> &'a str {
    let Some(value) = map.get(key) else {
        panic!("missing [package.metadata.app].{key} in Cargo.toml");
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
