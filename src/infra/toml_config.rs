use std::collections::HashMap;

use anyhow::{Context, Result, bail};

pub fn parse_sections(
    content: &str,
    config_name: &str,
) -> Result<HashMap<String, HashMap<String, String>>> {
    let mut sections: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut current_section: Option<String> = None;

    for (line_idx, raw_line) in content.lines().enumerate() {
        let line_num = line_idx + 1;
        let line = raw_line.split('#').next().map_or("", str::trim);
        if line.is_empty() {
            continue;
        }

        if line.starts_with('[') && line.ends_with(']') {
            let section_name = line[1..line.len() - 1].trim();
            if section_name.is_empty() {
                bail!("Empty section header at line {line_num}");
            }
            if sections.contains_key(section_name) {
                bail!("Duplicate {config_name} section [{section_name}] at line {line_num}");
            }
            sections.insert(section_name.to_owned(), HashMap::new());
            current_section = Some(section_name.to_owned());
            continue;
        }

        let Some(ref section_name) = current_section else {
            bail!("Key-value entry outside section at line {line_num}");
        };
        let Some((raw_key, raw_val)) = line.split_once('=') else {
            bail!("Invalid line in {config_name} config at line {line_num}: {line}");
        };

        let key = raw_key.trim();
        let val = raw_val.trim();
        if key.is_empty() || val.is_empty() {
            bail!("Empty key or value in {config_name} config at line {line_num}");
        }

        let entries = sections
            .get_mut(section_name)
            .with_context(|| format!("Missing section state for [{section_name}]"))?;
        if entries.insert(key.to_owned(), val.to_owned()).is_some() {
            bail!("Duplicate key '{key}' in [{section_name}] at line {line_num}");
        }
    }

    Ok(sections)
}

pub fn parse_field<T: std::str::FromStr, S: std::hash::BuildHasher>(
    keys: &mut HashMap<String, String, S>,
    section: &str,
    field: &str,
    config_name: &str,
) -> Result<T>
where
    <T as std::str::FromStr>::Err: std::fmt::Display,
{
    let raw = keys
        .remove(field)
        .with_context(|| format!("Missing key '{field}' in {config_name} section [{section}]"))?;
    raw.parse::<T>().map_err(|err| {
        anyhow::anyhow!("Invalid '{field}' in {config_name} section [{section}] ('{raw}'): {err}")
    })
}

pub fn parse_int_field<T: std::str::FromStr, S: std::hash::BuildHasher>(
    keys: &mut HashMap<String, String, S>,
    section: &str,
    field: &str,
    config_name: &str,
) -> Result<T>
where
    <T as std::str::FromStr>::Err: std::fmt::Display,
{
    let raw = keys
        .remove(field)
        .with_context(|| format!("Missing key '{field}' in {config_name} section [{section}]"))?;
    let clean = raw.replace('_', "");
    clean.parse::<T>().map_err(|err| {
        anyhow::anyhow!("Invalid '{field}' in {config_name} section [{section}] ('{raw}'): {err}")
    })
}
