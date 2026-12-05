use sqlx::{MySql, MySqlConnection, MySqlPool, Transaction};
use uuid::Uuid;

use crate::features::loadout::dto::{KeychainDto, StatTrakBatchItem, StickerSlotDto};
use crate::features::loadout::model::{
    AgentPatchRow, AgentRow, GloveRow, GraffitiRow, KnifeRow, LoadoutCategory, LoadoutTeam,
    MusicKitRow, PinRow, WeaponKeychainRow, WeaponSkinRow, WeaponStickerRow,
};

#[derive(Debug)]
pub enum RepoWriteError {
    RevisionMismatch,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for RepoWriteError {
    fn from(value: sqlx::Error) -> Self {
        Self::Database(value)
    }
}

pub async fn get_revision(
    pool: &MySqlPool,
    steam_id64: &str,
    category: LoadoutCategory,
) -> Result<u64, sqlx::Error> {
    let row = sqlx::query_scalar::<_, u64>(
        "SELECT revision FROM igame_loadout_revisions WHERE steam_id64 = ? AND category = ? LIMIT 1",
    )
    .bind(steam_id64)
    .bind(category.as_str())
    .fetch_optional(pool)
    .await?;

    let Some(rev) = row else {
        return Ok(0);
    };
    Ok(rev)
}

async fn check_and_lock_revision(
    conn: &mut MySqlConnection,
    steam_id64: &str,
    category: LoadoutCategory,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    let row = sqlx::query_scalar::<_, u64>(
        "SELECT revision FROM igame_loadout_revisions WHERE steam_id64 = ? AND category = ? FOR UPDATE",
    )
    .bind(steam_id64)
    .bind(category.as_str())
    .fetch_optional(&mut *conn)
    .await?;

    let current: u64 = row.unwrap_or_default();

    if let Some(expected) = expected_revision
        && expected != current
    {
        return Err(RepoWriteError::RevisionMismatch);
    }

    Ok(current)
}

async fn bump_revision(
    conn: &mut MySqlConnection,
    steam_id64: &str,
    category: LoadoutCategory,
) -> Result<u64, sqlx::Error> {
    sqlx::query(
        "INSERT INTO igame_loadout_revisions (steam_id64, category, revision) VALUES (?, ?, 1) ON DUPLICATE KEY UPDATE revision = revision + 1",
    )
    .bind(steam_id64)
    .bind(category.as_str())
    .execute(&mut *conn)
    .await?;

    sqlx::query_scalar::<_, u64>(
        "SELECT revision FROM igame_loadout_revisions WHERE steam_id64 = ? AND category = ? LIMIT 1",
    )
    .bind(steam_id64)
    .bind(category.as_str())
    .fetch_one(conn)
    .await
}

async fn begin_category_write(
    pool: &MySqlPool,
    steam_id64: &str,
    category: LoadoutCategory,
    expected_revision: Option<u64>,
) -> Result<(Transaction<'static, MySql>, u64), RepoWriteError> {
    let mut tx = pool.begin().await?;
    let current = check_and_lock_revision(&mut tx, steam_id64, category, expected_revision).await?;
    Ok((tx, current))
}

async fn finish_category_write(
    mut tx: Transaction<'static, MySql>,
    steam_id64: &str,
    category: LoadoutCategory,
    current: u64,
    changed: bool,
) -> Result<u64, sqlx::Error> {
    let revision = if changed {
        bump_revision(&mut tx, steam_id64, category).await?
    } else {
        current
    };
    tx.commit().await?;
    Ok(revision)
}

pub async fn list_weapon_skins(
    pool: &MySqlPool,
    steam_id64: &str,
) -> Result<
    (
        u64,
        Vec<WeaponSkinRow>,
        Vec<WeaponStickerRow>,
        Vec<WeaponKeychainRow>,
    ),
    sqlx::Error,
> {
    let revision = get_revision(pool, steam_id64, LoadoutCategory::Weapons).await?;
    let skins = sqlx::query_as::<_, WeaponSkinRow>(
        "SELECT id, team, weapon_defindex, paint_id, wear, seed, nametag, stattrak, stattrak_count FROM igame_weapon_skins WHERE steam_id64 = ? ORDER BY weapon_defindex ASC, team ASC",
    )
    .bind(steam_id64)
    .fetch_all(pool)
    .await?;

    if skins.is_empty() {
        return Ok((revision, skins, Vec::new(), Vec::new()));
    }

    let stickers = sqlx::query_as::<_, WeaponStickerRow>(
        "SELECT st.skin_id, st.slot, st.sticker_id, st.schema_id, st.offset_x, st.offset_y, st.wear, st.scale, st.rotation FROM igame_weapon_stickers st INNER JOIN igame_weapon_skins sk ON sk.id = st.skin_id WHERE sk.steam_id64 = ? ORDER BY st.slot ASC",
    )
    .bind(steam_id64)
    .fetch_all(pool)
    .await?;

    let keychains = sqlx::query_as::<_, WeaponKeychainRow>(
        "SELECT kc.skin_id, kc.keychain_id, kc.offset_x, kc.offset_y, kc.offset_z, kc.seed FROM igame_weapon_keychains kc INNER JOIN igame_weapon_skins sk ON sk.id = kc.skin_id WHERE sk.steam_id64 = ?",
    )
    .bind(steam_id64)
    .fetch_all(pool)
    .await?;

    Ok((revision, skins, stickers, keychains))
}

#[allow(clippy::too_many_arguments)]
pub async fn upsert_weapon_skin(
    pool: &MySqlPool,
    steam_id64: &str,
    team: LoadoutTeam,
    defindex: u16,
    paint_id: u32,
    wear: f64,
    seed: u16,
    nametag: Option<&str>,
    stattrak: bool,
    stattrak_count: Option<u32>,
    stickers: &[StickerSlotDto],
    keychain: Option<&KeychainDto>,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    let (mut tx, current) = begin_category_write(
        pool,
        steam_id64,
        LoadoutCategory::Weapons,
        expected_revision,
    )
    .await?;

    let new_id = Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO igame_weapon_skins (id, steam_id64, team, weapon_defindex, paint_id, wear, seed, nametag, stattrak, stattrak_count) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, COALESCE(?, 0)) ON DUPLICATE KEY UPDATE paint_id = VALUES(paint_id), wear = VALUES(wear), seed = VALUES(seed), nametag = VALUES(nametag), stattrak = VALUES(stattrak), stattrak_count = COALESCE(?, stattrak_count)",
    )
    .bind(&new_id)
    .bind(steam_id64)
    .bind(team.as_u8())
    .bind(defindex)
    .bind(paint_id)
    .bind(wear)
    .bind(seed)
    .bind(nametag)
    .bind(stattrak)
    .bind(stattrak_count)
    .bind(stattrak_count)
    .execute(&mut *tx)
    .await?;

    let skin_id = sqlx::query_scalar::<_, String>(
        "SELECT id FROM igame_weapon_skins WHERE steam_id64 = ? AND team = ? AND weapon_defindex = ? LIMIT 1",
    )
    .bind(steam_id64)
    .bind(team.as_u8())
    .bind(defindex)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query("DELETE FROM igame_weapon_stickers WHERE skin_id = ?")
        .bind(&skin_id)
        .execute(&mut *tx)
        .await?;

    for sticker in stickers {
        let row_id = Uuid::now_v7().to_string();
        sqlx::query(
            "INSERT INTO igame_weapon_stickers (id, skin_id, slot, sticker_id, schema_id, offset_x, offset_y, wear, scale, rotation) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(row_id)
        .bind(&skin_id)
        .bind(sticker.slot)
        .bind(sticker.sticker_id)
        .bind(sticker.schema_id)
        .bind(sticker.offset_x)
        .bind(sticker.offset_y)
        .bind(sticker.wear)
        .bind(sticker.scale)
        .bind(sticker.rotation)
        .execute(&mut *tx)
        .await?;
    }

    sqlx::query("DELETE FROM igame_weapon_keychains WHERE skin_id = ?")
        .bind(&skin_id)
        .execute(&mut *tx)
        .await?;

    if let Some(kc) = keychain {
        let row_id = Uuid::now_v7().to_string();
        sqlx::query(
            "INSERT INTO igame_weapon_keychains (id, skin_id, keychain_id, offset_x, offset_y, offset_z, seed) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(row_id)
        .bind(&skin_id)
        .bind(kc.keychain_id)
        .bind(kc.offset_x)
        .bind(kc.offset_y)
        .bind(kc.offset_z)
        .bind(kc.seed)
        .execute(&mut *tx)
        .await?;
    }

    Ok(finish_category_write(tx, steam_id64, LoadoutCategory::Weapons, current, true).await?)
}

pub async fn delete_weapon_skin(
    pool: &MySqlPool,
    steam_id64: &str,
    team: LoadoutTeam,
    defindex: u16,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    let (mut tx, current) = begin_category_write(
        pool,
        steam_id64,
        LoadoutCategory::Weapons,
        expected_revision,
    )
    .await?;
    let res = sqlx::query(
        "DELETE FROM igame_weapon_skins WHERE steam_id64 = ? AND team = ? AND weapon_defindex = ?",
    )
    .bind(steam_id64)
    .bind(team.as_u8())
    .bind(defindex)
    .execute(&mut *tx)
    .await?;
    Ok(finish_category_write(
        tx,
        steam_id64,
        LoadoutCategory::Weapons,
        current,
        res.rows_affected() > 0,
    )
    .await?)
}

pub async fn reset_weapon_stattrak(
    pool: &MySqlPool,
    steam_id64: &str,
    team: LoadoutTeam,
    defindex: u16,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    let (mut tx, current) = begin_category_write(
        pool,
        steam_id64,
        LoadoutCategory::Weapons,
        expected_revision,
    )
    .await?;
    let res = sqlx::query(
        "UPDATE igame_weapon_skins SET stattrak_count = 0 WHERE steam_id64 = ? AND team = ? AND weapon_defindex = ? AND stattrak_count > 0",
    )
    .bind(steam_id64)
    .bind(team.as_u8())
    .bind(defindex)
    .execute(&mut *tx)
    .await?;
    Ok(finish_category_write(
        tx,
        steam_id64,
        LoadoutCategory::Weapons,
        current,
        res.rows_affected() > 0,
    )
    .await?)
}

pub async fn list_knives(
    pool: &MySqlPool,
    steam_id64: &str,
    active_only: bool,
) -> Result<(u64, Vec<KnifeRow>), sqlx::Error> {
    let revision = get_revision(pool, steam_id64, LoadoutCategory::Knives).await?;
    let query = if active_only {
        "SELECT team, knife_defindex, is_active, paint_id, wear, seed, nametag, stattrak, stattrak_count FROM igame_knives WHERE steam_id64 = ? AND is_active = 1 ORDER BY team ASC"
    } else {
        "SELECT team, knife_defindex, is_active, paint_id, wear, seed, nametag, stattrak, stattrak_count FROM igame_knives WHERE steam_id64 = ? ORDER BY team ASC, knife_defindex ASC"
    };
    let rows = sqlx::query_as::<_, KnifeRow>(query)
        .bind(steam_id64)
        .fetch_all(pool)
        .await?;
    Ok((revision, rows))
}

#[allow(clippy::too_many_arguments)]
pub async fn upsert_knife(
    pool: &MySqlPool,
    steam_id64: &str,
    team: LoadoutTeam,
    knife_defindex: u16,
    paint_id: u32,
    wear: f64,
    seed: u16,
    nametag: Option<&str>,
    stattrak: bool,
    stattrak_count: Option<u32>,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    let (mut tx, current) =
        begin_category_write(pool, steam_id64, LoadoutCategory::Knives, expected_revision).await?;
    sqlx::query(
        "UPDATE igame_knives SET is_active = 0 WHERE steam_id64 = ? AND team = ? AND knife_defindex <> ? AND is_active = 1",
    )
    .bind(steam_id64)
    .bind(team.as_u8())
    .bind(knife_defindex)
    .execute(&mut *tx)
    .await?;

    let row_id = Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO igame_knives (id, steam_id64, team, knife_defindex, is_active, paint_id, wear, seed, nametag, stattrak, stattrak_count) VALUES (?, ?, ?, ?, 1, ?, ?, ?, ?, ?, COALESCE(?, 0)) ON DUPLICATE KEY UPDATE is_active = 1, paint_id = VALUES(paint_id), wear = VALUES(wear), seed = VALUES(seed), nametag = VALUES(nametag), stattrak = VALUES(stattrak), stattrak_count = COALESCE(?, stattrak_count)",
    )
    .bind(row_id)
    .bind(steam_id64)
    .bind(team.as_u8())
    .bind(knife_defindex)
    .bind(paint_id)
    .bind(wear)
    .bind(seed)
    .bind(nametag)
    .bind(stattrak)
    .bind(stattrak_count)
    .bind(stattrak_count)
    .execute(&mut *tx)
    .await?;

    Ok(finish_category_write(tx, steam_id64, LoadoutCategory::Knives, current, true).await?)
}

pub async fn deactivate_knife(
    pool: &MySqlPool,
    steam_id64: &str,
    team: LoadoutTeam,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    let (mut tx, current) =
        begin_category_write(pool, steam_id64, LoadoutCategory::Knives, expected_revision).await?;
    let res = sqlx::query(
        "UPDATE igame_knives SET is_active = 0 WHERE steam_id64 = ? AND team = ? AND is_active = 1",
    )
    .bind(steam_id64)
    .bind(team.as_u8())
    .execute(&mut *tx)
    .await?;
    Ok(finish_category_write(
        tx,
        steam_id64,
        LoadoutCategory::Knives,
        current,
        res.rows_affected() > 0,
    )
    .await?)
}

pub async fn reset_knife_stattrak(
    pool: &MySqlPool,
    steam_id64: &str,
    team: LoadoutTeam,
    defindex: u16,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    let (mut tx, current) =
        begin_category_write(pool, steam_id64, LoadoutCategory::Knives, expected_revision).await?;
    let res = sqlx::query(
        "UPDATE igame_knives SET stattrak_count = 0 WHERE steam_id64 = ? AND team = ? AND knife_defindex = ? AND stattrak_count > 0",
    )
    .bind(steam_id64)
    .bind(team.as_u8())
    .bind(defindex)
    .execute(&mut *tx)
    .await?;
    Ok(finish_category_write(
        tx,
        steam_id64,
        LoadoutCategory::Knives,
        current,
        res.rows_affected() > 0,
    )
    .await?)
}

pub async fn list_gloves(
    pool: &MySqlPool,
    steam_id64: &str,
    active_only: bool,
) -> Result<(u64, Vec<GloveRow>), sqlx::Error> {
    let revision = get_revision(pool, steam_id64, LoadoutCategory::Gloves).await?;
    let query = if active_only {
        "SELECT team, glove_defindex, is_active, paint_id, wear, seed FROM igame_gloves WHERE steam_id64 = ? AND is_active = 1 ORDER BY team ASC"
    } else {
        "SELECT team, glove_defindex, is_active, paint_id, wear, seed FROM igame_gloves WHERE steam_id64 = ? ORDER BY team ASC, glove_defindex ASC"
    };
    let rows = sqlx::query_as::<_, GloveRow>(query)
        .bind(steam_id64)
        .fetch_all(pool)
        .await?;
    Ok((revision, rows))
}

#[allow(clippy::too_many_arguments)]
pub async fn upsert_glove(
    pool: &MySqlPool,
    steam_id64: &str,
    team: LoadoutTeam,
    glove_defindex: u16,
    paint_id: u32,
    wear: f64,
    seed: u16,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    let (mut tx, current) =
        begin_category_write(pool, steam_id64, LoadoutCategory::Gloves, expected_revision).await?;
    sqlx::query(
        "UPDATE igame_gloves SET is_active = 0 WHERE steam_id64 = ? AND team = ? AND glove_defindex <> ? AND is_active = 1",
    )
    .bind(steam_id64)
    .bind(team.as_u8())
    .bind(glove_defindex)
    .execute(&mut *tx)
    .await?;

    let row_id = Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO igame_gloves (id, steam_id64, team, glove_defindex, is_active, paint_id, wear, seed) VALUES (?, ?, ?, ?, 1, ?, ?, ?) ON DUPLICATE KEY UPDATE is_active = 1, paint_id = VALUES(paint_id), wear = VALUES(wear), seed = VALUES(seed)",
    )
    .bind(row_id)
    .bind(steam_id64)
    .bind(team.as_u8())
    .bind(glove_defindex)
    .bind(paint_id)
    .bind(wear)
    .bind(seed)
    .execute(&mut *tx)
    .await?;

    Ok(finish_category_write(tx, steam_id64, LoadoutCategory::Gloves, current, true).await?)
}

pub async fn deactivate_glove(
    pool: &MySqlPool,
    steam_id64: &str,
    team: LoadoutTeam,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    let (mut tx, current) =
        begin_category_write(pool, steam_id64, LoadoutCategory::Gloves, expected_revision).await?;
    let res = sqlx::query(
        "UPDATE igame_gloves SET is_active = 0 WHERE steam_id64 = ? AND team = ? AND is_active = 1",
    )
    .bind(steam_id64)
    .bind(team.as_u8())
    .execute(&mut *tx)
    .await?;
    Ok(finish_category_write(
        tx,
        steam_id64,
        LoadoutCategory::Gloves,
        current,
        res.rows_affected() > 0,
    )
    .await?)
}

pub async fn list_agents_and_patches(
    pool: &MySqlPool,
    steam_id64: &str,
) -> Result<(u64, Vec<AgentRow>, Vec<AgentPatchRow>), sqlx::Error> {
    let revision = get_revision(pool, steam_id64, LoadoutCategory::Agents).await?;
    let agents = sqlx::query_as::<_, AgentRow>(
        "SELECT team, agent_defindex FROM igame_agents WHERE steam_id64 = ? ORDER BY team ASC",
    )
    .bind(steam_id64)
    .fetch_all(pool)
    .await?;

    let patches = sqlx::query_as::<_, AgentPatchRow>(
        "SELECT team, slot, patch_id FROM igame_agent_patches WHERE steam_id64 = ? ORDER BY team ASC, slot ASC",
    )
    .bind(steam_id64)
    .fetch_all(pool)
    .await?;

    Ok((revision, agents, patches))
}

pub async fn upsert_agent(
    pool: &MySqlPool,
    steam_id64: &str,
    team: LoadoutTeam,
    agent_defindex: u32,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    let (mut tx, current) =
        begin_category_write(pool, steam_id64, LoadoutCategory::Agents, expected_revision).await?;
    let row_id = Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO igame_agents (id, steam_id64, team, agent_defindex) VALUES (?, ?, ?, ?) ON DUPLICATE KEY UPDATE agent_defindex = VALUES(agent_defindex)",
    )
    .bind(row_id)
    .bind(steam_id64)
    .bind(team.as_u8())
    .bind(agent_defindex)
    .execute(&mut *tx)
    .await?;
    Ok(finish_category_write(tx, steam_id64, LoadoutCategory::Agents, current, true).await?)
}

pub async fn delete_agent(
    pool: &MySqlPool,
    steam_id64: &str,
    team: LoadoutTeam,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    let (mut tx, current) =
        begin_category_write(pool, steam_id64, LoadoutCategory::Agents, expected_revision).await?;
    let res = sqlx::query("DELETE FROM igame_agents WHERE steam_id64 = ? AND team = ?")
        .bind(steam_id64)
        .bind(team.as_u8())
        .execute(&mut *tx)
        .await?;
    Ok(finish_category_write(
        tx,
        steam_id64,
        LoadoutCategory::Agents,
        current,
        res.rows_affected() > 0,
    )
    .await?)
}

pub async fn upsert_agent_patch(
    pool: &MySqlPool,
    steam_id64: &str,
    team: LoadoutTeam,
    slot: u8,
    patch_id: u32,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    let (mut tx, current) =
        begin_category_write(pool, steam_id64, LoadoutCategory::Agents, expected_revision).await?;

    let changed = if patch_id == 0 {
        let res = sqlx::query(
            "DELETE FROM igame_agent_patches WHERE steam_id64 = ? AND team = ? AND slot = ?",
        )
        .bind(steam_id64)
        .bind(team.as_u8())
        .bind(slot)
        .execute(&mut *tx)
        .await?;
        res.rows_affected() > 0
    } else {
        let row_id = Uuid::now_v7().to_string();
        sqlx::query(
            "INSERT INTO igame_agent_patches (id, steam_id64, team, slot, patch_id) VALUES (?, ?, ?, ?, ?) ON DUPLICATE KEY UPDATE patch_id = VALUES(patch_id)",
        )
        .bind(row_id)
        .bind(steam_id64)
        .bind(team.as_u8())
        .bind(slot)
        .bind(patch_id)
        .execute(&mut *tx)
        .await?;
        true
    };

    Ok(finish_category_write(tx, steam_id64, LoadoutCategory::Agents, current, changed).await?)
}

pub async fn delete_agent_patch(
    pool: &MySqlPool,
    steam_id64: &str,
    team: LoadoutTeam,
    slot: u8,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    upsert_agent_patch(pool, steam_id64, team, slot, 0, expected_revision).await
}

pub async fn get_music_kit(
    pool: &MySqlPool,
    steam_id64: &str,
) -> Result<(u64, Option<MusicKitRow>), sqlx::Error> {
    let revision = get_revision(pool, steam_id64, LoadoutCategory::MusicKit).await?;
    let row = sqlx::query_as::<_, MusicKitRow>(
        "SELECT music_kit_id FROM igame_music_kits WHERE steam_id64 = ? LIMIT 1",
    )
    .bind(steam_id64)
    .fetch_optional(pool)
    .await?;
    Ok((revision, row))
}

pub async fn upsert_music_kit(
    pool: &MySqlPool,
    steam_id64: &str,
    music_kit_id: u32,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    let (mut tx, current) = begin_category_write(
        pool,
        steam_id64,
        LoadoutCategory::MusicKit,
        expected_revision,
    )
    .await?;
    let row_id = Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO igame_music_kits (id, steam_id64, music_kit_id) VALUES (?, ?, ?) ON DUPLICATE KEY UPDATE music_kit_id = VALUES(music_kit_id)",
    )
    .bind(row_id)
    .bind(steam_id64)
    .bind(music_kit_id)
    .execute(&mut *tx)
    .await?;
    Ok(finish_category_write(tx, steam_id64, LoadoutCategory::MusicKit, current, true).await?)
}

pub async fn delete_music_kit(
    pool: &MySqlPool,
    steam_id64: &str,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    let (mut tx, current) = begin_category_write(
        pool,
        steam_id64,
        LoadoutCategory::MusicKit,
        expected_revision,
    )
    .await?;
    let res = sqlx::query("DELETE FROM igame_music_kits WHERE steam_id64 = ?")
        .bind(steam_id64)
        .execute(&mut *tx)
        .await?;
    Ok(finish_category_write(
        tx,
        steam_id64,
        LoadoutCategory::MusicKit,
        current,
        res.rows_affected() > 0,
    )
    .await?)
}

pub async fn get_pin(
    pool: &MySqlPool,
    steam_id64: &str,
) -> Result<(u64, Option<PinRow>), sqlx::Error> {
    let revision = get_revision(pool, steam_id64, LoadoutCategory::Pin).await?;
    let row =
        sqlx::query_as::<_, PinRow>("SELECT pin_id FROM igame_pins WHERE steam_id64 = ? LIMIT 1")
            .bind(steam_id64)
            .fetch_optional(pool)
            .await?;
    Ok((revision, row))
}

pub async fn upsert_pin(
    pool: &MySqlPool,
    steam_id64: &str,
    pin_id: u32,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    let (mut tx, current) =
        begin_category_write(pool, steam_id64, LoadoutCategory::Pin, expected_revision).await?;
    let row_id = Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO igame_pins (id, steam_id64, pin_id) VALUES (?, ?, ?) ON DUPLICATE KEY UPDATE pin_id = VALUES(pin_id)",
    )
    .bind(row_id)
    .bind(steam_id64)
    .bind(pin_id)
    .execute(&mut *tx)
    .await?;
    Ok(finish_category_write(tx, steam_id64, LoadoutCategory::Pin, current, true).await?)
}

pub async fn delete_pin(
    pool: &MySqlPool,
    steam_id64: &str,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    let (mut tx, current) =
        begin_category_write(pool, steam_id64, LoadoutCategory::Pin, expected_revision).await?;
    let res = sqlx::query("DELETE FROM igame_pins WHERE steam_id64 = ?")
        .bind(steam_id64)
        .execute(&mut *tx)
        .await?;
    Ok(finish_category_write(
        tx,
        steam_id64,
        LoadoutCategory::Pin,
        current,
        res.rows_affected() > 0,
    )
    .await?)
}

pub async fn get_graffiti(
    pool: &MySqlPool,
    steam_id64: &str,
) -> Result<(u64, Option<GraffitiRow>), sqlx::Error> {
    let revision = get_revision(pool, steam_id64, LoadoutCategory::Graffiti).await?;
    let row = sqlx::query_as::<_, GraffitiRow>(
        "SELECT graffiti_id, tint_id FROM igame_graffiti WHERE steam_id64 = ? LIMIT 1",
    )
    .bind(steam_id64)
    .fetch_optional(pool)
    .await?;
    Ok((revision, row))
}

pub async fn upsert_graffiti(
    pool: &MySqlPool,
    steam_id64: &str,
    graffiti_id: u32,
    tint_id: u32,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    let (mut tx, current) = begin_category_write(
        pool,
        steam_id64,
        LoadoutCategory::Graffiti,
        expected_revision,
    )
    .await?;
    let row_id = Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO igame_graffiti (id, steam_id64, graffiti_id, tint_id) VALUES (?, ?, ?, ?) ON DUPLICATE KEY UPDATE graffiti_id = VALUES(graffiti_id), tint_id = VALUES(tint_id)",
    )
    .bind(row_id)
    .bind(steam_id64)
    .bind(graffiti_id)
    .bind(tint_id)
    .execute(&mut *tx)
    .await?;
    Ok(finish_category_write(tx, steam_id64, LoadoutCategory::Graffiti, current, true).await?)
}

pub async fn delete_graffiti(
    pool: &MySqlPool,
    steam_id64: &str,
    expected_revision: Option<u64>,
) -> Result<u64, RepoWriteError> {
    let (mut tx, current) = begin_category_write(
        pool,
        steam_id64,
        LoadoutCategory::Graffiti,
        expected_revision,
    )
    .await?;
    let res = sqlx::query("DELETE FROM igame_graffiti WHERE steam_id64 = ?")
        .bind(steam_id64)
        .execute(&mut *tx)
        .await?;
    Ok(finish_category_write(
        tx,
        steam_id64,
        LoadoutCategory::Graffiti,
        current,
        res.rows_affected() > 0,
    )
    .await?)
}

pub async fn increment_stattrak_batch(
    pool: &MySqlPool,
    items: &[StatTrakBatchItem],
) -> Result<(u64, Vec<(String, LoadoutCategory)>), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let mut updated = 0_u64;
    let mut touched = std::collections::HashSet::new();

    for item in items {
        let is_knife =
            item.defindex == 42 || item.defindex == 59 || (500..600).contains(&item.defindex);
        let (rows_affected, category) = if is_knife {
            let res = sqlx::query(
                "UPDATE igame_knives SET stattrak_count = LEAST(4294967295, stattrak_count + ?) WHERE steam_id64 = ? AND team = ? AND knife_defindex = ? AND stattrak = 1",
            )
            .bind(item.delta)
            .bind(&item.steam_id64)
            .bind(item.team)
            .bind(item.defindex)
            .execute(&mut *tx)
            .await?;
            (res.rows_affected(), LoadoutCategory::Knives)
        } else {
            let res = sqlx::query(
                "UPDATE igame_weapon_skins SET stattrak_count = LEAST(4294967295, stattrak_count + ?) WHERE steam_id64 = ? AND team = ? AND weapon_defindex = ? AND stattrak = 1",
            )
            .bind(item.delta)
            .bind(&item.steam_id64)
            .bind(item.team)
            .bind(item.defindex)
            .execute(&mut *tx)
            .await?;
            (res.rows_affected(), LoadoutCategory::Weapons)
        };

        if rows_affected > 0 {
            updated = updated.saturating_add(rows_affected);
            touched.insert((item.steam_id64.clone(), category));
        }
    }

    for (steam_id64, category) in &touched {
        bump_revision(&mut tx, steam_id64, *category).await?;
    }

    tx.commit().await?;
    Ok((updated, touched.into_iter().collect()))
}
