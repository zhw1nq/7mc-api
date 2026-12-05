import argparse
import json
import os
import re
import sys
import time
import urllib.parse
from collections import defaultdict
from pathlib import Path

import pymysql

DEFAULT_KNIFE_CLASS_TO_DEFINDEX = {
    "weapon_bayonet": 500,
    "weapon_knife_css": 503,
    "weapon_knife_flip": 505,
    "weapon_knife_gut": 506,
    "weapon_knife_karambit": 507,
    "weapon_knife_m9_bayonet": 508,
    "weapon_knife_tactical": 509,
    "weapon_knife_falchion": 512,
    "weapon_knife_survival_bowie": 514,
    "weapon_knife_butterfly": 515,
    "weapon_knife_push": 516,
    "weapon_knife_cord": 517,
    "weapon_knife_canis": 518,
    "weapon_knife_ursus": 519,
    "weapon_knife_gypsy_jackknife": 520,
    "weapon_knife_outdoor": 521,
    "weapon_knife_stiletto": 522,
    "weapon_knife_widowmaker": 523,
    "weapon_knife_skeleton": 525,
    "weapon_knife_kukri": 526,
}

REQUIRED_TARGET_TABLES = (
    "igame_weapon_skins",
    "igame_weapon_stickers",
    "igame_weapon_keychains",
    "igame_knives",
    "igame_gloves",
    "igame_agents",
    "igame_music_kits",
    "igame_loadout_revisions",
)


def make_uuid_v7():
    ms = int(time.time() * 1000) & ((1 << 48) - 1)
    rand = os.urandom(10)
    rand_a = ((rand[0] << 8) | rand[1]) & 0x0FFF
    rand_b = int.from_bytes(rand[2:10], "big") & ((1 << 62) - 1)
    value = (ms << 80) | (0x7 << 76) | (rand_a << 64) | (0x2 << 62) | rand_b
    h = f"{value:032x}"
    return f"{h[0:8]}-{h[8:12]}-{h[12:16]}-{h[16:20]}-{h[20:32]}"


def parse_database_url(env_path):
    raw_url = None
    with open(env_path, "r", encoding="utf-8") as handle:
        for line in handle:
            stripped = line.strip()
            if stripped.startswith("DATABASE_URL="):
                raw_url = stripped.split("=", 1)[1].strip().strip('"').strip("'")
                break
    if not raw_url:
        raise RuntimeError(f"DATABASE_URL not found in {env_path}")
    match = re.match(r"^mysql://([^:]+):([^@]*)@([^:/]+)(?::(\d+))?/([^?]+)", raw_url)
    if not match:
        raise RuntimeError(f"Invalid MySQL DATABASE_URL in {env_path}")
    user, pwd, host, port, db_name = match.groups()
    return {
        "host": host,
        "port": int(port or "3306"),
        "user": urllib.parse.unquote(user),
        "password": urllib.parse.unquote(pwd),
        "database": db_name,
    }


def load_knife_map(cs2_skins_path):
    mapping = dict(DEFAULT_KNIFE_CLASS_TO_DEFINDEX)
    if cs2_skins_path and cs2_skins_path.exists():
        items = json.loads(cs2_skins_path.read_text(encoding="utf-8"))
        for item in items:
            cat_id = (item.get("category") or {}).get("id")
            weapon = item.get("weapon") or {}
            weapon_id = weapon.get("weapon_id")
            classname = weapon.get("id")
            if cat_id == "sfui_invpanel_filter_melee" and isinstance(weapon_id, int) and isinstance(classname, str):
                if classname.startswith("weapon_"):
                    mapping[classname] = weapon_id
    return mapping


def is_knife_defindex(defindex):
    return defindex in (42, 59) or 500 <= defindex < 600


def is_glove_defindex(defindex):
    return defindex == 4725 or defindex > 5000


def is_weapon_defindex(defindex):
    return not is_knife_defindex(defindex) and not is_glove_defindex(defindex) and defindex < 100


def clamp_float(value, low=0.0, high=1.0):
    try:
        parsed = float(value)
    except (TypeError, ValueError):
        return low
    if parsed != parsed:
        return low
    return min(high, max(low, parsed))


def clamp_int(value, low, high):
    try:
        parsed = int(value)
    except (TypeError, ValueError):
        return low
    return min(high, max(low, parsed))


def parse_sticker(slot, raw_value):
    if not raw_value:
        return None
    parts = str(raw_value).strip().split(";")
    if len(parts) != 7:
        return None
    try:
        sticker_id = int(parts[0])
    except ValueError:
        return None
    if sticker_id <= 0:
        return None
    schema_id = clamp_int(parts[1], 0, 4294967295)
    offset_x = clamp_float(parts[2].replace(",", "."), -10.0, 10.0)
    offset_y = clamp_float(parts[3].replace(",", "."), -10.0, 10.0)
    wear = clamp_float(parts[4].replace(",", "."), 0.0, 1.0)
    scale = clamp_float(parts[5].replace(",", "."), 0.05, 5.0)
    if scale <= 0:
        scale = 1.0
    rotation = clamp_float(parts[6].replace(",", "."), -360.0, 360.0)
    return (slot, sticker_id, schema_id, offset_x, offset_y, wear, scale, rotation)


def parse_keychain(raw_value):
    if not raw_value:
        return None
    parts = str(raw_value).strip().split(";")
    if len(parts) != 5:
        return None
    try:
        keychain_id = int(parts[0])
    except ValueError:
        return None
    if keychain_id <= 0:
        return None
    offset_x = clamp_float(parts[1].replace(",", "."), -10.0, 10.0)
    offset_y = clamp_float(parts[2].replace(",", "."), -10.0, 10.0)
    offset_z = clamp_float(parts[3].replace(",", "."), -10.0, 10.0)
    seed = clamp_int(parts[4], 0, 4294967295)
    return (keychain_id, offset_x, offset_y, offset_z, seed)


def clean_nametag(raw_value):
    if raw_value is None:
        return None
    trimmed = str(raw_value).strip()
    if not trimmed:
        return None
    return trimmed[:128]


def chunked(seq, size):
    for i in range(0, len(seq), size):
        yield seq[i : i + size]


def check_target_tables(cursor, target_db):
    cursor.execute(
        "SELECT table_name FROM information_schema.tables WHERE table_schema = %s AND table_name IN %s",
        (target_db, REQUIRED_TARGET_TABLES),
    )
    existing = {row[0] for row in cursor.fetchall()}
    missing = [name for name in REQUIRED_TARGET_TABLES if name not in existing]
    return existing, missing


def fetch_source_snapshot(src_cur, knife_map):
    src_cur.execute(
        "SELECT steamid, weapon_team, knife FROM wp_player_knife WHERE weapon_team IN (2, 3)"
    )
    active_knives = {}
    unmapped_knives = []
    for steamid, team, classname in src_cur.fetchall():
        defindex = knife_map.get(classname)
        if defindex is None:
            unmapped_knives.append((steamid, team, classname))
        else:
            active_knives[(steamid, int(team))] = defindex

    src_cur.execute(
        "SELECT steamid, weapon_team, weapon_defindex FROM wp_player_gloves WHERE weapon_team IN (2, 3)"
    )
    active_gloves = {(s, int(t)): int(d) for s, t, d in src_cur.fetchall()}

    src_cur.execute(
        "SELECT steamid, weapon_team, weapon_defindex, weapon_paint_id, weapon_wear, weapon_seed, "
        "weapon_nametag, weapon_stattrak, weapon_stattrak_count, "
        "weapon_sticker_0, weapon_sticker_1, weapon_sticker_2, weapon_sticker_3, weapon_sticker_4, weapon_sticker_5, "
        "weapon_keychain FROM wp_player_skins WHERE weapon_team IN (2, 3)"
    )

    weapons = []
    knives_by_key = {}
    gloves_by_key = {}
    revisions = defaultdict(set)

    for row in src_cur.fetchall():
        (
            steamid,
            team,
            defindex,
            paint_id,
            wear,
            seed,
            nametag,
            stattrak,
            stattrak_count,
            st0,
            st1,
            st2,
            st3,
            st4,
            st5,
            kc,
        ) = row
        team = int(team)
        defindex = int(defindex)
        paint_id = clamp_int(paint_id, 0, 4294967295)
        wear = clamp_float(wear, 0.0, 1.0)
        seed = clamp_int(seed, 0, 1000)
        cleaned_tag = clean_nametag(nametag)
        is_st = 1 if int(stattrak or 0) != 0 else 0
        st_count = clamp_int(stattrak_count or 0, 0, 4294967295)

        if is_weapon_defindex(defindex):
            stickers = []
            for slot, raw_st in enumerate((st0, st1, st2, st3, st4, st5)):
                parsed = parse_sticker(slot, raw_st)
                if parsed:
                    stickers.append(parsed)
            keychain = parse_keychain(kc)
            weapons.append(
                {
                    "steam_id64": steamid,
                    "team": team,
                    "defindex": defindex,
                    "paint_id": paint_id,
                    "wear": wear,
                    "seed": seed,
                    "nametag": cleaned_tag,
                    "stattrak": is_st,
                    "stattrak_count": st_count,
                    "stickers": stickers,
                    "keychain": keychain,
                }
            )
            revisions["weapons"].add(steamid)
        elif is_knife_defindex(defindex):
            is_active = 1 if active_knives.get((steamid, team)) == defindex else 0
            knives_by_key[(steamid, team, defindex)] = (
                steamid,
                team,
                defindex,
                is_active,
                paint_id,
                wear,
                seed,
                cleaned_tag,
                is_st,
                st_count,
            )
            revisions["knives"].add(steamid)
        elif is_glove_defindex(defindex):
            is_active = 1 if active_gloves.get((steamid, team)) == defindex else 0
            gloves_by_key[(steamid, team, defindex)] = (
                steamid,
                team,
                defindex,
                is_active,
                paint_id,
                wear,
                seed,
            )
            revisions["gloves"].add(steamid)

    for (steamid, team), defindex in active_knives.items():
        if (steamid, team, defindex) not in knives_by_key:
            knives_by_key[(steamid, team, defindex)] = (
                steamid,
                team,
                defindex,
                1,
                0,
                0.000001,
                0,
                None,
                0,
                0,
            )
            revisions["knives"].add(steamid)

    for (steamid, team), defindex in active_gloves.items():
        if (steamid, team, defindex) not in gloves_by_key:
            gloves_by_key[(steamid, team, defindex)] = (
                steamid,
                team,
                defindex,
                1,
                0,
                0.000001,
                0,
            )
            revisions["gloves"].add(steamid)

    src_cur.execute(
        "SELECT steamid, weapon_team, agent_index FROM wp_player_agents WHERE weapon_team IN (2, 3)"
    )
    agents = [(s, int(t), int(a)) for s, t, a in src_cur.fetchall()]
    for s, _, _ in agents:
        revisions["agents"].add(s)

    src_cur.execute("SELECT steamid, MAX(music_id) FROM wp_player_music GROUP BY steamid")
    music_kits = [(s, int(m)) for s, m in src_cur.fetchall()]
    for s, _ in music_kits:
        revisions["music_kit"].add(s)

    return {
        "weapons": weapons,
        "knives": list(knives_by_key.values()),
        "gloves": list(gloves_by_key.values()),
        "agents": agents,
        "music_kits": music_kits,
        "revisions": revisions,
        "unmapped_knives": unmapped_knives,
    }


def apply_migration(dst_conn, payload, batch_size):
    cur = dst_conn.cursor()

    weapon_rows = [
        (
            make_uuid_v7(),
            w["steam_id64"],
            w["team"],
            w["defindex"],
            w["paint_id"],
            w["wear"],
            w["seed"],
            w["nametag"],
            w["stattrak"],
            w["stattrak_count"],
        )
        for w in payload["weapons"]
    ]
    for idx, batch in enumerate(chunked(weapon_rows, batch_size), start=1):
        cur.executemany(
            "INSERT INTO igame_weapon_skins "
            "(id, steam_id64, team, weapon_defindex, paint_id, wear, seed, nametag, stattrak, stattrak_count) "
            "VALUES (%s, %s, %s, %s, %s, %s, %s, %s, %s, %s) "
            "ON DUPLICATE KEY UPDATE "
            "paint_id = VALUES(paint_id), wear = VALUES(wear), seed = VALUES(seed), "
            "nametag = VALUES(nametag), stattrak = VALUES(stattrak), "
            "stattrak_count = GREATEST(stattrak_count, VALUES(stattrak_count))",
            batch,
        )
        dst_conn.commit()
        print(f"  weapons batch {idx}: {len(batch)} rows")

    skins_with_extras = [w for w in payload["weapons"] if w["stickers"] or w["keychain"]]
    if skins_with_extras:
        for batch in chunked(skins_with_extras, batch_size):
            for w in batch:
                cur.execute(
                    "SELECT id FROM igame_weapon_skins WHERE steam_id64 = %s AND team = %s AND weapon_defindex = %s LIMIT 1",
                    (w["steam_id64"], w["team"], w["defindex"]),
                )
                row = cur.fetchone()
                if not row:
                    continue
                skin_id = row[0]
                for slot, st_id, schema_id, ox, oy, wear, scale, rot in w["stickers"]:
                    cur.execute(
                        "INSERT INTO igame_weapon_stickers "
                        "(id, skin_id, slot, sticker_id, schema_id, offset_x, offset_y, wear, scale, rotation) "
                        "VALUES (%s, %s, %s, %s, %s, %s, %s, %s, %s, %s) "
                        "ON DUPLICATE KEY UPDATE "
                        "sticker_id = VALUES(sticker_id), schema_id = VALUES(schema_id), "
                        "offset_x = VALUES(offset_x), offset_y = VALUES(offset_y), "
                        "wear = VALUES(wear), scale = VALUES(scale), rotation = VALUES(rotation)",
                        (make_uuid_v7(), skin_id, slot, st_id, schema_id, ox, oy, wear, scale, rot),
                    )
                if w["keychain"]:
                    kc_id, ox, oy, oz, seed = w["keychain"]
                    cur.execute(
                        "INSERT INTO igame_weapon_keychains "
                        "(id, skin_id, keychain_id, offset_x, offset_y, offset_z, seed) "
                        "VALUES (%s, %s, %s, %s, %s, %s, %s) "
                        "ON DUPLICATE KEY UPDATE "
                        "keychain_id = VALUES(keychain_id), offset_x = VALUES(offset_x), "
                        "offset_y = VALUES(offset_y), offset_z = VALUES(offset_z), seed = VALUES(seed)",
                        (make_uuid_v7(), skin_id, kc_id, ox, oy, oz, seed),
                    )
            dst_conn.commit()
        print(f"  stickers/keychains synced for {len(skins_with_extras)} skins")

    knife_rows = [(make_uuid_v7(), *row) for row in payload["knives"]]
    for idx, batch in enumerate(chunked(knife_rows, batch_size), start=1):
        cur.executemany(
            "INSERT INTO igame_knives "
            "(id, steam_id64, team, knife_defindex, is_active, paint_id, wear, seed, nametag, stattrak, stattrak_count) "
            "VALUES (%s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s) "
            "ON DUPLICATE KEY UPDATE "
            "is_active = VALUES(is_active), paint_id = VALUES(paint_id), wear = VALUES(wear), "
            "seed = VALUES(seed), nametag = VALUES(nametag), stattrak = VALUES(stattrak), "
            "stattrak_count = GREATEST(stattrak_count, VALUES(stattrak_count))",
            batch,
        )
        dst_conn.commit()
        print(f"  knives batch {idx}: {len(batch)} rows")

    glove_rows = [(make_uuid_v7(), *row) for row in payload["gloves"]]
    for idx, batch in enumerate(chunked(glove_rows, batch_size), start=1):
        cur.executemany(
            "INSERT INTO igame_gloves "
            "(id, steam_id64, team, glove_defindex, is_active, paint_id, wear, seed) "
            "VALUES (%s, %s, %s, %s, %s, %s, %s, %s) "
            "ON DUPLICATE KEY UPDATE "
            "is_active = VALUES(is_active), paint_id = VALUES(paint_id), "
            "wear = VALUES(wear), seed = VALUES(seed)",
            batch,
        )
        dst_conn.commit()
        print(f"  gloves batch {idx}: {len(batch)} rows")

    if payload["agents"]:
        agent_rows = [(make_uuid_v7(), *row) for row in payload["agents"]]
        cur.executemany(
            "INSERT INTO igame_agents (id, steam_id64, team, agent_defindex) "
            "VALUES (%s, %s, %s, %s) "
            "ON DUPLICATE KEY UPDATE agent_defindex = VALUES(agent_defindex)",
            agent_rows,
        )
        dst_conn.commit()
        print(f"  agents: {len(agent_rows)} rows")

    if payload["music_kits"]:
        music_rows = [(make_uuid_v7(), *row) for row in payload["music_kits"]]
        for idx, batch in enumerate(chunked(music_rows, batch_size), start=1):
            cur.executemany(
                "INSERT INTO igame_music_kits (id, steam_id64, music_kit_id) "
                "VALUES (%s, %s, %s) "
                "ON DUPLICATE KEY UPDATE music_kit_id = VALUES(music_kit_id)",
                batch,
            )
            dst_conn.commit()
        print(f"  music_kits: {len(music_rows)} rows")

    rev_rows = []
    for category, steam_ids in payload["revisions"].items():
        for steam_id64 in steam_ids:
            rev_rows.append((steam_id64, category))
    for batch in chunked(rev_rows, batch_size):
        cur.executemany(
            "INSERT IGNORE INTO igame_loadout_revisions (steam_id64, category, revision) VALUES (%s, %s, 1)",
            batch,
        )
        dst_conn.commit()
    print(f"  revisions initialized: {len(rev_rows)} entries")


def main():
    parser = argparse.ArgumentParser(description="Migrate WeaponSkins data into 7mc-api igame_* tables")
    parser.add_argument("--env-file", default=".env.development")
    parser.add_argument("--source-db", default="vhming_skins")
    parser.add_argument("--cs2-skins", default="storage/cs2-data/en/skins.json")
    parser.add_argument("--batch-size", type=int, default=1000)
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()

    env_path = Path(args.env_file)
    if not env_path.exists():
        print(f"Env file not found: {env_path}", file=sys.stderr)
        sys.exit(1)

    db_cfg = parse_database_url(env_path)
    knife_map = load_knife_map(Path(args.cs2_skins))

    src_conn = pymysql.connect(
        host=db_cfg["host"],
        port=db_cfg["port"],
        user=db_cfg["user"],
        password=db_cfg["password"],
        database=args.source_db,
        charset="utf8mb4",
    )
    dst_conn = pymysql.connect(
        host=db_cfg["host"],
        port=db_cfg["port"],
        user=db_cfg["user"],
        password=db_cfg["password"],
        database=db_cfg["database"],
        charset="utf8mb4",
        autocommit=False,
    )

    try:
        dst_cur = dst_conn.cursor()
        _, missing_tables = check_target_tables(dst_cur, db_cfg["database"])
        print(f"Source DB: {args.source_db} -> Target DB: {db_cfg['database']} ({db_cfg['host']}:{db_cfg['port']})")
        if missing_tables:
            print(f"Missing target tables (run `cargo run -- migrate` first): {', '.join(missing_tables)}")
            if not args.dry_run:
                sys.exit(2)
        else:
            print("Target igame_* loadout tables verified")

        src_cur = src_conn.cursor()
        payload = fetch_source_snapshot(src_cur, knife_map)

        active_knives = sum(1 for row in payload["knives"] if row[3] == 1)
        active_gloves = sum(1 for row in payload["gloves"] if row[3] == 1)
        stickers_count = sum(len(w["stickers"]) for w in payload["weapons"])
        keychains_count = sum(1 for w in payload["weapons"] if w["keychain"] is not None)

        print(
            "Prepared rows: "
            f"weapons={len(payload['weapons'])} (stickers={stickers_count}, keychains={keychains_count}), "
            f"knives={len(payload['knives'])} (active={active_knives}), "
            f"gloves={len(payload['gloves'])} (active={active_gloves}), "
            f"agents={len(payload['agents'])}, "
            f"music_kits={len(payload['music_kits'])}"
        )
        if payload["unmapped_knives"]:
            print(f"Warning: {len(payload['unmapped_knives'])} unmapped knife entries skipped")

        if args.dry_run:
            print("Dry-run complete; no rows written.")
            return

        apply_migration(dst_conn, payload, max(100, args.batch_size))
        print("Migration complete.")
    finally:
        src_conn.close()
        dst_conn.close()


if __name__ == "__main__":
    main()
