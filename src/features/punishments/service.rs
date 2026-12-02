use std::collections::{BTreeMap, HashSet};

use chrono::{DateTime, FixedOffset, TimeDelta, Utc};
use sqlx::MySqlPool;
use uuid::Uuid;

use crate::features::punishments::dto::{
    ActiveIpBanInfo, ActivePunishmentInfo, CreatePunishmentRequest, IpPunishmentCheckResult,
    PunishmentCheckResult, PunishmentResponse, PunishmentSyncResult, RevokePunishmentRequest,
    RevokePunishmentResult, SyncBanItem, SyncPunishmentItem,
};
use crate::features::punishments::model::{PunishmentRow, PunishmentType};
use crate::features::punishments::repo::{self, NewPunishmentRecord};

const DEFAULT_ADMIN_NAME: &str = "SYSTEMS";
const DEFAULT_SERVER_SCOPE: &str = "*";
const DEFAULT_TARGET_TYPE: u8 = 1;
const UTC7_OFFSET_SECONDS: i32 = 7 * 3600;
const MYSQL_TIMESTAMP_MAX_SECS: i64 = 2_147_483_647;

#[derive(Debug)]
pub enum PunishmentsServiceError {
    InvalidDuration,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for PunishmentsServiceError {
    fn from(value: sqlx::Error) -> Self {
        Self::Database(value)
    }
}

#[derive(Clone)]
pub struct PunishmentsService {
    db: MySqlPool,
}

impl PunishmentsService {
    pub fn new(db: MySqlPool) -> Self {
        Self { db }
    }

    pub async fn check_player(
        &self,
        steam_id64: &str,
    ) -> Result<PunishmentCheckResult, PunishmentsServiceError> {
        let trimmed = steam_id64.trim();
        let now = Utc::now();
        let records = repo::find_active_by_steam_id(&self.db, trimmed, now).await?;

        let ban_candidates: Vec<&PunishmentRow> = records
            .iter()
            .filter(|rec| rec.punishment_type == PunishmentType::Ban.as_str())
            .collect();
        let mute_candidates: Vec<&PunishmentRow> = records
            .iter()
            .filter(|rec| is_mute_or_silence(&rec.punishment_type))
            .collect();
        let gag_candidates: Vec<&PunishmentRow> = records
            .iter()
            .filter(|rec| is_gag_or_silence(&rec.punishment_type))
            .collect();

        Ok(PunishmentCheckResult {
            steam_id64: trimmed.to_owned(),
            ban: select_strictest(&ban_candidates).map(map_active_info),
            mute: select_strictest(&mute_candidates).map(map_active_info),
            gag: select_strictest(&gag_candidates).map(map_active_info),
        })
    }

    pub async fn check_ip(
        &self,
        ip: &str,
    ) -> Result<IpPunishmentCheckResult, PunishmentsServiceError> {
        let trimmed = ip.trim();
        let now = Utc::now();
        let records = repo::find_active_ip_bans(&self.db, trimmed, now).await?;
        let refs: Vec<&PunishmentRow> = records.iter().collect();

        Ok(IpPunishmentCheckResult {
            ip: trimmed.to_owned(),
            ban: select_strictest(&refs).map(map_active_ip_ban_info),
        })
    }

    pub async fn create_punishment(
        &self,
        req: CreatePunishmentRequest,
    ) -> Result<PunishmentResponse, PunishmentsServiceError> {
        let duration_minutes = req.duration.unwrap_or_default();
        let now = Utc::now();
        let expires_at = if duration_minutes > 0 {
            let delta = TimeDelta::try_minutes(i64::from(duration_minutes))
                .ok_or(PunishmentsServiceError::InvalidDuration)?;
            let target = now
                .checked_add_signed(delta)
                .ok_or(PunishmentsServiceError::InvalidDuration)?;
            if target.timestamp() > MYSQL_TIMESTAMP_MAX_SECS {
                return Err(PunishmentsServiceError::InvalidDuration);
            }
            Some(target)
        } else {
            None
        };

        let admin_name = match normalize_optional_string(req.admin_name) {
            Some(name) => name,
            None => String::from(DEFAULT_ADMIN_NAME),
        };

        let server_scopes = match req.server_scopes {
            Some(scopes) => {
                let normalized: Vec<String> = scopes
                    .into_iter()
                    .map(|item| item.trim().to_owned())
                    .filter(|item| !item.is_empty())
                    .collect();
                if normalized.is_empty() {
                    vec![String::from(DEFAULT_SERVER_SCOPE)]
                } else {
                    normalized
                }
            }
            None => vec![String::from(DEFAULT_SERVER_SCOPE)],
        };

        let target_type = match req.target_type {
            Some(value) => value,
            None => DEFAULT_TARGET_TYPE,
        };

        let new_record = NewPunishmentRecord {
            id: Uuid::new_v4().to_string(),
            steam_id64: req.steam_id64.trim().to_owned(),
            player_name: req.player_name.trim().to_owned(),
            player_ip: normalize_optional_string(req.player_ip),
            target_type,
            punishment_type: req.punishment_type.as_str().to_owned(),
            server_scopes,
            created_server: normalize_optional_string(req.created_server),
            reason: req.reason.trim().to_owned(),
            duration: duration_minutes,
            expires_at,
            admin_steam_id64: normalize_optional_string(req.admin_steam_id64),
            admin_name,
        };

        let inserted = repo::insert_punishment(&self.db, &new_record).await?;
        Ok(map_punishment_response(inserted))
    }

    pub async fn revoke_punishment(
        &self,
        req: RevokePunishmentRequest,
    ) -> Result<RevokePunishmentResult, PunishmentsServiceError> {
        let now = Utc::now();
        let revoked_reason = normalize_optional_string(req.revoked_reason);
        let revoked_by_steam_id64 = normalize_optional_string(req.revoked_by_steam_id64);
        let revoked_by_name = normalize_optional_string(req.revoked_by_name);

        if let Some(id) = normalize_optional_string(req.id) {
            let affected = repo::revoke_by_id(
                &self.db,
                &id,
                now,
                revoked_reason.as_deref(),
                revoked_by_steam_id64.as_deref(),
                revoked_by_name.as_deref(),
            )
            .await?;
            return Ok(RevokePunishmentResult {
                revoked: affected > 0,
                revoked_count: affected,
            });
        }

        if let (Some(steam_id64), Some(punishment_type)) = (
            normalize_optional_string(req.steam_id64),
            req.punishment_type,
        ) {
            let affected = repo::revoke_by_steam_and_type(
                &self.db,
                &steam_id64,
                punishment_type.as_str(),
                now,
                revoked_reason.as_deref(),
                revoked_by_steam_id64.as_deref(),
                revoked_by_name.as_deref(),
            )
            .await?;
            return Ok(RevokePunishmentResult {
                revoked: affected > 0,
                revoked_count: affected,
            });
        }

        Ok(RevokePunishmentResult {
            revoked: false,
            revoked_count: 0,
        })
    }

    pub async fn sync_punishments(&self) -> Result<PunishmentSyncResult, PunishmentsServiceError> {
        let now = Utc::now();
        let records = repo::find_all_active(&self.db, now).await?;
        Ok(build_sync_result(&records, now))
    }
}

fn normalize_optional_string(value: Option<String>) -> Option<String> {
    value.and_then(|raw| {
        let trimmed = raw.trim().to_owned();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    })
}

fn is_ban(punishment_type: &str) -> bool {
    punishment_type == PunishmentType::Ban.as_str()
}

fn is_mute_or_silence(punishment_type: &str) -> bool {
    punishment_type == PunishmentType::Mute.as_str()
        || punishment_type == PunishmentType::Silence.as_str()
}

fn is_gag_or_silence(punishment_type: &str) -> bool {
    punishment_type == PunishmentType::Gag.as_str()
        || punishment_type == PunishmentType::Silence.as_str()
}

fn format_utc7(dt: DateTime<Utc>) -> String {
    let offset = FixedOffset::east_opt(UTC7_OFFSET_SECONDS).expect("valid UTC+7 offset");
    dt.with_timezone(&offset)
        .format("%Y-%m-%d %H:%M:%S")
        .to_string()
}

fn select_strictest<'a>(candidates: &[&'a PunishmentRow]) -> Option<&'a PunishmentRow> {
    if candidates.is_empty() {
        return None;
    }
    if let Some(permanent) = candidates
        .iter()
        .copied()
        .find(|row| row.expires_at.is_none())
    {
        return Some(permanent);
    }
    candidates
        .iter()
        .copied()
        .max_by_key(|row| row.expires_at.map(|dt| dt.timestamp_millis()))
}

fn map_active_info(row: &PunishmentRow) -> ActivePunishmentInfo {
    ActivePunishmentInfo {
        id: row.id.clone(),
        reason: row.reason.clone(),
        expires_at: row.expires_at.map(|dt| dt.timestamp()),
        expires_at_utc7: row.expires_at.map(format_utc7),
        admin: row.admin_name.clone(),
    }
}

fn map_active_ip_ban_info(row: &PunishmentRow) -> ActiveIpBanInfo {
    ActiveIpBanInfo {
        id: row.id.clone(),
        reason: row.reason.clone(),
        expires_at: row.expires_at.map(|dt| dt.timestamp()),
        expires_at_utc7: row.expires_at.map(format_utc7),
        admin: row.admin_name.clone(),
        linked_steam_id64: row.steam_id64.clone(),
        linked_player_name: row.player_name.clone(),
    }
}

fn map_punishment_response(row: PunishmentRow) -> PunishmentResponse {
    PunishmentResponse {
        id: row.id,
        steam_id64: row.steam_id64,
        player_name: row.player_name,
        player_ip: row.player_ip,
        target_type: row.target_type,
        punishment_type: row.punishment_type,
        server_scopes: row.server_scopes.0,
        created_server: row.created_server,
        reason: row.reason,
        duration: row.duration,
        expires_at: row.expires_at,
        admin_steam_id64: row.admin_steam_id64,
        admin_name: row.admin_name,
        admin_portal_user_id: row.admin_portal_user_id,
        status: row.status,
        revoked_at: row.revoked_at,
        revoked_reason: row.revoked_reason,
        revoked_by_steam_id64: row.revoked_by_steam_id64,
        revoked_by_name: row.revoked_by_name,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

fn group_strictest_by_steam<'a>(
    records: &'a [PunishmentRow],
    predicate: fn(&str) -> bool,
) -> Vec<(String, &'a PunishmentRow)> {
    let mut grouped: BTreeMap<&str, Vec<&'a PunishmentRow>> = BTreeMap::new();
    for row in records {
        if predicate(&row.punishment_type) {
            grouped
                .entry(row.steam_id64.as_str())
                .or_default()
                .push(row);
        }
    }

    let mut selected = Vec::with_capacity(grouped.len());
    for (steam_id, candidates) in grouped {
        if let Some(strictest) = select_strictest(&candidates) {
            selected.push((steam_id.to_owned(), strictest));
        }
    }
    selected
}

fn build_sync_result(records: &[PunishmentRow], now: DateTime<Utc>) -> PunishmentSyncResult {
    let mut used_ids: HashSet<String> = HashSet::new();

    let bans: Vec<SyncBanItem> = group_strictest_by_steam(records, is_ban)
        .into_iter()
        .map(|(steam_id64, row)| {
            used_ids.insert(row.id.clone());
            SyncBanItem {
                id: row.id.clone(),
                steam_id64,
                ip: row.player_ip.clone(),
                expires_at: row.expires_at.map(|dt| dt.timestamp()),
            }
        })
        .collect();

    let mutes: Vec<SyncPunishmentItem> = group_strictest_by_steam(records, is_mute_or_silence)
        .into_iter()
        .map(|(steam_id64, row)| {
            used_ids.insert(row.id.clone());
            SyncPunishmentItem {
                id: row.id.clone(),
                steam_id64,
                expires_at: row.expires_at.map(|dt| dt.timestamp()),
            }
        })
        .collect();

    let gags: Vec<SyncPunishmentItem> = group_strictest_by_steam(records, is_gag_or_silence)
        .into_iter()
        .map(|(steam_id64, row)| {
            used_ids.insert(row.id.clone());
            SyncPunishmentItem {
                id: row.id.clone(),
                steam_id64,
                expires_at: row.expires_at.map(|dt| dt.timestamp()),
            }
        })
        .collect();

    PunishmentSyncResult {
        total: used_ids.len(),
        synced_at: now.timestamp(),
        bans,
        mutes,
        gags,
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use sqlx::types::Json;

    use super::*;

    fn sample_row(
        id: &str,
        steam_id64: &str,
        ptype: &str,
        expires_at: Option<DateTime<Utc>>,
    ) -> PunishmentRow {
        let now = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        PunishmentRow {
            id: id.to_owned(),
            steam_id64: steam_id64.to_owned(),
            player_name: String::from("Player"),
            player_ip: Some(String::from("1.2.3.4")),
            target_type: 1,
            punishment_type: ptype.to_owned(),
            server_scopes: Json(vec![String::from("*")]),
            created_server: Some(String::from("Retake #1")),
            reason: String::from("Rule violation"),
            duration: 60,
            expires_at,
            admin_steam_id64: None,
            admin_name: String::from("Admin"),
            admin_portal_user_id: None,
            status: String::from("ACTIVE"),
            revoked_at: None,
            revoked_reason: None,
            revoked_by_steam_id64: None,
            revoked_by_name: None,
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn format_utc7_shifts_timezone_across_midnight() {
        let dt = Utc.with_ymd_and_hms(2026, 12, 1, 18, 30, 5).unwrap();
        assert_eq!(format_utc7(dt), "2026-12-02 01:30:05");
    }

    #[test]
    fn select_strictest_prefers_permanent_then_latest_expiry() {
        let t1 = Utc.with_ymd_and_hms(2026, 12, 1, 12, 0, 0).unwrap();
        let t2 = Utc.with_ymd_and_hms(2026, 12, 2, 12, 0, 0).unwrap();
        let r1 = sample_row("id-1", "76561198000000001", "BAN", Some(t1));
        let r2 = sample_row("id-2", "76561198000000001", "BAN", Some(t2));
        let perm = sample_row("id-perm", "76561198000000001", "BAN", None);

        assert!(select_strictest(&[]).is_none());
        assert_eq!(select_strictest(&[&r1, &r2]).unwrap().id, "id-2");
        assert_eq!(select_strictest(&[&r1, &perm, &r2]).unwrap().id, "id-perm");
    }

    #[test]
    fn build_sync_result_maps_silence_to_both_and_deduplicates_total() {
        let t1 = Utc.with_ymd_and_hms(2026, 12, 5, 0, 0, 0).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap();
        let silence = sample_row("id-silence", "76561198000000001", "SILENCE", Some(t1));
        let ban = sample_row("id-ban", "76561198000000002", "BAN", None);

        let sync = build_sync_result(&[silence, ban], now);
        assert_eq!(sync.bans.len(), 1);
        assert_eq!(sync.mutes.len(), 1);
        assert_eq!(sync.gags.len(), 1);
        assert_eq!(sync.mutes[0].id, "id-silence");
        assert_eq!(sync.gags[0].id, "id-silence");
        assert_eq!(sync.total, 2);
        assert_eq!(sync.synced_at, now.timestamp());
    }
}
