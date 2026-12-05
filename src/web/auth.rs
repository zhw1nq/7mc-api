use std::sync::Arc;

use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use chrono::{DateTime, Utc};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::infra::state::AppState;
use crate::web::dev_skip;
use crate::web::error::AppError;

pub const ADMIN_EFFECTIVE_CACHE_PREFIX: &str = "admin:effective:v2:";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ApiKeyPrincipal {
    pub id: String,
    pub name: String,
    pub prefix: String,
    pub scopes: Vec<String>,
    pub rate_limit_per_minute: i32,
    pub expires_at: Option<DateTime<Utc>>,
    pub is_active: bool,
}

impl ApiKeyPrincipal {
    pub fn require(&self, required_scopes: &[&str]) -> Result<(), AppError> {
        if has_permission(&self.scopes, required_scopes) {
            Ok(())
        } else {
            Err(AppError::Forbidden(format!(
                "Insufficient API key permissions. Required: {}",
                required_scopes.join(", ")
            )))
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct JwtClaims {
    pub sub: String,
    pub seven_id: Option<String>,
    pub email: Option<String>,
    pub name: Option<String>,
    pub status: Option<String>,
    pub iat: i64,
    pub exp: i64,
    pub iss: Option<String>,
    pub sid: Option<String>,
    pub jti: Option<String>,
    pub steam_id64: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdminPrincipal {
    pub user_id: String,
    pub steam_id64: Option<String>,
    pub permissions: Vec<String>,
    pub is_system: bool,
    pub expires_at: Option<DateTime<Utc>>,
}

impl AdminPrincipal {
    pub fn require(&self, required_permissions: &[&str]) -> Result<(), AppError> {
        if self.is_system || has_permission(&self.permissions, required_permissions) {
            Ok(())
        } else {
            Err(AppError::Forbidden(String::from(
                "Insufficient admin permissions",
            )))
        }
    }
}

pub struct RequireApiKey(pub Option<ApiKeyPrincipal>);

impl RequireApiKey {
    pub fn require(&self, required_scopes: &[&str]) -> Result<(), AppError> {
        match &self.0 {
            Some(principal) => principal.require(required_scopes),
            None => Ok(()),
        }
    }
}

impl FromRequestParts<AppState> for RequireApiKey {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        if dev_skip::is_auth_skipped(&state.config) {
            return Ok(Self(None));
        }

        let raw_key = parts
            .headers
            .get("x-api-key")
            .and_then(|val| val.to_str().ok())
            .map(str::trim)
            .filter(|val| !val.is_empty())
            .ok_or_else(|| {
                AppError::Unauthorized(String::from("Missing API key. Provide X-API-KEY header."))
            })?;

        let principal = validate_api_key(state, raw_key).await?;
        Ok(Self(Some(principal)))
    }
}

pub struct RequireJwt(pub Option<JwtClaims>);

impl FromRequestParts<AppState> for RequireJwt {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|val| val.to_str().ok())
            .and_then(|header| header.strip_prefix("Bearer "))
            .map(str::trim)
            .filter(|val| !val.is_empty());

        if dev_skip::is_auth_skipped(&state.config) && token.is_none() {
            return Ok(Self(None));
        }

        let token = token
            .ok_or_else(|| AppError::Unauthorized(String::from("Missing authorization token")))?;

        let claims = verify_jwt_claims(state, token).await?;
        Ok(Self(Some(claims)))
    }
}

pub struct OptionalJwt(pub Option<JwtClaims>);

impl FromRequestParts<AppState> for OptionalJwt {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|val| val.to_str().ok())
            .and_then(|header| header.strip_prefix("Bearer "))
            .map(str::trim)
            .filter(|val| !val.is_empty());

        let Some(token) = token else {
            return Ok(Self(None));
        };

        let claims = verify_jwt_claims(state, token).await?;
        Ok(Self(Some(claims)))
    }
}

pub struct RequireAdmin(pub Option<AdminPrincipal>);

impl RequireAdmin {
    pub fn require(&self, required_permissions: &[&str]) -> Result<(), AppError> {
        match &self.0 {
            Some(principal) => principal.require(required_permissions),
            None => Ok(()),
        }
    }
}

impl FromRequestParts<AppState> for RequireAdmin {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        if dev_skip::is_auth_skipped(&state.config) {
            return Ok(Self(None));
        }

        let RequireJwt(maybe_claims) = RequireJwt::from_request_parts(parts, state).await?;
        let claims = maybe_claims
            .ok_or_else(|| AppError::Unauthorized(String::from("Missing authorization token")))?;
        let principal = resolve_admin_principal(state, &claims).await?;
        Ok(Self(Some(principal)))
    }
}

pub async fn has_admin_permission_if_jwt(
    state: &AppState,
    claims: Option<&JwtClaims>,
    required_permission: &str,
) -> bool {
    let Some(claims) = claims else {
        return true;
    };
    if claims.sub == "system" {
        return true;
    }
    match resolve_admin_principal(state, claims).await {
        Ok(principal) => principal.require(&[required_permission]).is_ok(),
        Err(_) => false,
    }
}

pub struct RequireServerKey;

impl FromRequestParts<AppState> for RequireServerKey {
    type Rejection = AppError;

    fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> impl std::future::Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(check_server_key_header(parts, state))
    }
}

fn check_server_key_header(parts: &Parts, state: &AppState) -> Result<RequireServerKey, AppError> {
    if dev_skip::is_auth_skipped(&state.config) {
        return Ok(RequireServerKey);
    }

    let provided = parts
        .headers
        .get("api-server-key")
        .and_then(|val| val.to_str().ok())
        .map(str::trim)
        .filter(|val| !val.is_empty())
        .ok_or_else(|| {
            AppError::Unauthorized(String::from(
                "Missing Server API key. Provide API-SERVER-KEY header.",
            ))
        })?;

    if !verify_server_key(provided, &state.config.api_server_key) {
        return Err(AppError::Unauthorized(String::from(
            "Invalid Server API key.",
        )));
    }

    Ok(RequireServerKey)
}

pub fn verify_server_key(provided: &str, expected: &str) -> bool {
    let provided_bytes = provided.as_bytes();
    let expected_bytes = expected.as_bytes();
    if provided_bytes.is_empty()
        || expected_bytes.is_empty()
        || provided_bytes.len() != expected_bytes.len()
    {
        return false;
    }
    bool::from(provided_bytes.ct_eq(expected_bytes))
}

pub fn match_scope(assigned_scope: &str, required_scope: &str) -> bool {
    if assigned_scope == "*" || assigned_scope == "*:*" || assigned_scope == "*.*" {
        return true;
    }
    if assigned_scope == required_scope {
        return true;
    }

    let assigned_parts: Vec<&str> = assigned_scope.split([':', '.']).collect();
    let required_parts: Vec<&str> = required_scope.split([':', '.']).collect();

    for (idx, part) in assigned_parts.iter().enumerate() {
        if *part == "*" {
            if idx + 1 == assigned_parts.len() {
                return required_parts.len() > idx;
            }
            if required_parts.get(idx).is_none() {
                return false;
            }
            continue;
        }
        if required_parts.get(idx) != Some(part) {
            return false;
        }
    }

    assigned_parts.len() == required_parts.len()
}

pub fn has_permission(assigned_scopes: &[String], required_permissions: &[&str]) -> bool {
    if required_permissions.is_empty() {
        return true;
    }
    if assigned_scopes.is_empty() {
        return false;
    }

    required_permissions.iter().all(|required| {
        assigned_scopes
            .iter()
            .any(|assigned| match_scope(assigned, required))
    })
}

async fn validate_api_key(state: &AppState, raw_key: &str) -> Result<ApiKeyPrincipal, AppError> {
    let key_hash = sha256_hex(raw_key);
    let cache_key = format!("apikey:{key_hash}");

    let principal = if let Some(cached) =
        load_cached_json::<ApiKeyPrincipal>(state, &cache_key).await
    {
        cached
    } else {
        let row = sqlx::query_as::<_, ApiKeyRow>(
            "SELECT id, name, prefix, CAST(scopes AS CHAR) AS scopes_raw, rate_limit_per_minute, expires_at, is_active FROM api_keys WHERE key_hash = ? LIMIT 1",
        )
        .bind(&key_hash)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AppError::Unauthorized(String::from("Invalid or inactive API key.")))?;

        let scopes = parse_json_string_vec(row.scopes_raw.as_deref());
        let data = ApiKeyPrincipal {
            id: row.id,
            name: row.name,
            prefix: row.prefix,
            scopes,
            rate_limit_per_minute: row.rate_limit_per_minute,
            expires_at: row.expires_at,
            is_active: row.is_active,
        };

        store_cached_json(
            state,
            &cache_key,
            &data,
            state.config.cache.auth.api_key_ttl_secs,
        )
        .await;
        data
    };

    if !principal.is_active {
        return Err(AppError::Unauthorized(String::from(
            "Invalid or inactive API key.",
        )));
    }
    if let Some(expires_at) = principal.expires_at
        && expires_at <= Utc::now()
    {
        return Err(AppError::Unauthorized(String::from(
            "Invalid or inactive API key.",
        )));
    }

    check_api_key_rate_limit(state, &principal.id, principal.rate_limit_per_minute).await?;

    let last_used_key = format!("apikey:used:{}", principal.id);
    if state.l1_cache.get(&last_used_key).await.is_none() {
        state
            .l1_cache
            .insert(last_used_key, Arc::new(String::from("1")))
            .await;
        let db = state.db.clone();
        let key_id = principal.id.clone();
        tokio::spawn(async move {
            let _ = sqlx::query("UPDATE api_keys SET last_used_at = NOW() WHERE id = ?")
                .bind(key_id)
                .execute(&db)
                .await;
        });
    }

    Ok(principal)
}

async fn check_api_key_rate_limit(
    state: &AppState,
    key_id: &str,
    limit_per_minute: i32,
) -> Result<(), AppError> {
    if limit_per_minute <= 0 {
        return Ok(());
    }
    let window = Utc::now().timestamp() / 60;
    let rate_key = format!("ratelimit:apikey:{key_id}:{window}");
    match state.redis.incr_with_ttl(&rate_key, 60).await {
        Some(count) => {
            let limit = u64::try_from(limit_per_minute).unwrap_or(u64::MAX);
            if count > limit {
                return Err(AppError::TooManyRequests(format!(
                    "Too Many Requests: API key rate limit of {limit_per_minute} requests/min exceeded"
                )));
            }
        }
        None if state.config.is_production() => {
            return Err(AppError::ServiceUnavailable(String::from(
                "API key rate limit verification unavailable",
            )));
        }
        None => {}
    }
    Ok(())
}

async fn verify_jwt_claims(state: &AppState, token: &str) -> Result<JwtClaims, AppError> {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.set_issuer(&[&state.config.jwt_issuer]);
    validation.validate_exp = true;
    validation.validate_nbf = true;

    let decoding_key = DecodingKey::from_secret(state.config.jwt_access_secret.as_bytes())
        .map_err(|_| AppError::Internal(anyhow::anyhow!("Invalid JWT secret configuration")))?;

    let decoded = decode::<JwtClaims>(token, &decoding_key, &validation)
        .map_err(|_| AppError::Unauthorized(String::from("Invalid or expired token")))?;

    if is_token_revoked(state, &decoded.claims).await? {
        return Err(AppError::Unauthorized(String::from(
            "Token has been revoked",
        )));
    }

    Ok(decoded.claims)
}

async fn is_token_revoked(state: &AppState, claims: &JwtClaims) -> Result<bool, AppError> {
    let issued_at_ms = claims.iat.saturating_mul(1000);

    if let Some(sid) = claims.sid.as_deref() {
        let key = format!("auth:revoked:session:{sid}");
        if let Some(revoked_at) = read_revoked_timestamp(state, &key).await?
            && issued_at_ms <= revoked_at
        {
            return Ok(true);
        }
    }

    let user_key = format!("auth:revoked:user:{}", claims.sub);
    if let Some(revoked_at) = read_revoked_timestamp(state, &user_key).await?
        && issued_at_ms <= revoked_at
    {
        return Ok(true);
    }

    Ok(false)
}

async fn read_revoked_timestamp(state: &AppState, key: &str) -> Result<Option<i64>, AppError> {
    if let Some(cached) = state.l1_cache.get(key).await
        && let Ok(ts) = cached.parse::<i64>()
    {
        return Ok(Some(ts));
    }

    let raw_opt = match state.redis.get_raw_checked(key).await {
        Ok(val) => val,
        Err(_) if state.config.is_production() => {
            return Err(AppError::ServiceUnavailable(String::from(
                "Authentication revocation check unavailable",
            )));
        }
        Err(_) => return Ok(None),
    };

    let Some(raw) = raw_opt else {
        return Ok(None);
    };
    let Some(parsed) = raw.trim().parse::<i64>().ok() else {
        return Ok(None);
    };
    state
        .l1_cache
        .insert(key.to_owned(), Arc::new(parsed.to_string()))
        .await;
    Ok(Some(parsed))
}

async fn resolve_admin_principal(
    state: &AppState,
    claims: &JwtClaims,
) -> Result<AdminPrincipal, AppError> {
    if claims.sub == "system" {
        return Ok(AdminPrincipal {
            user_id: claims.sub.clone(),
            steam_id64: claims.steam_id64.clone(),
            permissions: vec![String::from("*")],
            is_system: true,
            expires_at: None,
        });
    }

    let cache_key = format!("{ADMIN_EFFECTIVE_CACHE_PREFIX}{}", claims.sub);
    if let Some(cached) = load_cached_json::<AdminPrincipal>(state, &cache_key).await {
        if let Some(expires_at) = cached.expires_at
            && expires_at <= Utc::now()
        {
            return Err(AppError::Forbidden(String::from(
                "Insufficient admin permissions",
            )));
        }
        return Ok(cached);
    }

    let portal_user = sqlx::query_as::<_, PortalUserRow>(
        "SELECT id, status, banned FROM `user` WHERE id = ? LIMIT 1",
    )
    .bind(&claims.sub)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::Forbidden(String::from("Portal identity is not active")))?;

    if portal_user.banned.unwrap_or(false) || portal_user.status.as_deref() != Some("active") {
        return Err(AppError::Forbidden(String::from(
            "Portal identity is not active",
        )));
    }

    let steam_profile = sqlx::query_as::<_, PortalSteamRow>(
        "SELECT steam_id_64 FROM steam_profile WHERE user_id = ? LIMIT 1",
    )
    .bind(&claims.sub)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::Forbidden(String::from("Insufficient admin permissions")))?;

    let admin_row = sqlx::query_as::<_, AdminAccessRow>(
        "SELECT a.id, CAST(a.permissions AS CHAR) AS admin_perms, CAST(g.permissions AS CHAR) AS group_perms, a.expires_at, a.revoked_at FROM igame_admins a LEFT JOIN igame_admin_groups g ON g.id = a.group_id WHERE a.portal_user_id = ? OR a.steam_id64 = ? ORDER BY a.revoked_at IS NOT NULL ASC, a.updated_at DESC LIMIT 1",
    )
    .bind(&claims.sub)
    .bind(&steam_profile.steam_id_64)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::Forbidden(String::from("Insufficient admin permissions")))?;

    if admin_row.revoked_at.is_some() {
        return Err(AppError::Forbidden(String::from(
            "Insufficient admin permissions",
        )));
    }
    if let Some(expires_at) = admin_row.expires_at
        && expires_at <= Utc::now()
    {
        return Err(AppError::Forbidden(String::from(
            "Insufficient admin permissions",
        )));
    }

    let permissions = if admin_row.group_perms.is_some() {
        parse_json_string_vec(admin_row.group_perms.as_deref())
    } else {
        parse_json_string_vec(admin_row.admin_perms.as_deref())
    };

    let principal = AdminPrincipal {
        user_id: claims.sub.clone(),
        steam_id64: Some(steam_profile.steam_id_64),
        permissions,
        is_system: false,
        expires_at: admin_row.expires_at,
    };

    store_cached_json(
        state,
        &cache_key,
        &principal,
        state.config.cache.auth.admin_access_ttl_secs,
    )
    .await;
    Ok(principal)
}

async fn load_cached_json<T: serde::de::DeserializeOwned>(
    state: &AppState,
    key: &str,
) -> Option<T> {
    if let Some(raw) = state.l1_cache.get(key).await
        && let Ok(parsed) = sonic_rs::from_str(&raw)
    {
        return Some(parsed);
    }

    let from_redis = state.redis.get_raw(key).await?;
    let parsed = sonic_rs::from_str(&from_redis).ok()?;
    state
        .l1_cache
        .insert(key.to_owned(), Arc::new(from_redis))
        .await;
    Some(parsed)
}

async fn store_cached_json<T: Serialize + Sync>(
    state: &AppState,
    key: &str,
    value: &T,
    ttl_secs: i64,
) {
    if let Ok(raw) = sonic_rs::to_string(value) {
        state.l1_cache.insert(key.to_owned(), Arc::new(raw)).await;
    }
    state.redis.set_json(key, value, ttl_secs).await;
}

fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

fn parse_json_string_vec(raw: Option<&str>) -> Vec<String> {
    match raw {
        Some(text) => sonic_rs::from_str::<Vec<String>>(text).unwrap_or_default(),
        None => Vec::new(),
    }
}

#[derive(sqlx::FromRow)]
struct ApiKeyRow {
    id: String,
    name: String,
    prefix: String,
    scopes_raw: Option<String>,
    rate_limit_per_minute: i32,
    expires_at: Option<DateTime<Utc>>,
    is_active: bool,
}

#[derive(sqlx::FromRow)]
struct PortalUserRow {
    #[allow(dead_code)]
    id: String,
    status: Option<String>,
    banned: Option<bool>,
}

#[derive(sqlx::FromRow)]
struct PortalSteamRow {
    steam_id_64: String,
}

#[derive(sqlx::FromRow)]
struct AdminAccessRow {
    #[allow(dead_code)]
    id: String,
    admin_perms: Option<String>,
    group_perms: Option<String>,
    expires_at: Option<DateTime<Utc>>,
    revoked_at: Option<DateTime<Utc>>,
}

#[cfg(test)]
mod tests {
    use super::{has_permission, match_scope, verify_server_key};

    #[test]
    fn scope_matcher_handles_colons_dots_and_wildcards() {
        assert!(match_scope("*", "api:steam:profile:read"));
        assert!(match_scope("api:*", "api:steam:profile:read"));
        assert!(match_scope("api:steam:*", "api:steam:profile:read"));
        assert!(match_scope("web.*", "web.admin.servers.rcon"));
        assert!(match_scope("web.admin.*", "web.admin.cs2.data.sync"));
        assert!(match_scope(
            "web.admin.cs2.*.read",
            "web.admin.cs2.data.read"
        ));
        assert!(!match_scope(
            "web.admin.cs2.*.read",
            "web.admin.cs2.cache.invalidate"
        ));
        assert!(!match_scope("web.admin.*", "web.svip.perk"));
        assert!(!match_scope("web.admin.*", "web.admin"));
        assert!(!match_scope(
            "api:steam:avatar:read",
            "api:steam:profile:read"
        ));
        assert!(!match_scope("steam:profile:read", "api:steam:profile:read"));
    }

    #[test]
    fn has_permission_checks_all_required_entries() {
        let scopes = vec![
            String::from("api:steam:*"),
            String::from("api:discord:profile:read"),
        ];
        assert!(has_permission(&scopes, &["api:steam:profile:read"]));
        assert!(!has_permission(
            &scopes,
            &["api:steam:profile:read", "api:faceit:profile:read"]
        ));
    }

    #[test]
    fn server_key_verification_is_exact_and_non_empty() {
        assert!(verify_server_key(
            "secret-server-key-123",
            "secret-server-key-123"
        ));
        assert!(!verify_server_key(
            "secret-server-key-124",
            "secret-server-key-123"
        ));
        assert!(!verify_server_key("short", "secret-server-key-123"));
        assert!(!verify_server_key("", ""));
    }
}
