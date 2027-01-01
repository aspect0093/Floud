use crate::crypto::{
    constant_time_eq, decrypt_laravel, generate_user_token, ip_allowed, sha256_hex,
    APPLICATION_KEY_PREFIX, CLIENT_KEY_PREFIX, USER_TOKEN_PREFIX,
};
use crate::error::{ApiError, ApiResult};
use crate::models::{ApiKeyRow, UserRow};
use crate::state::AppState;
use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum::http::HeaderMap;
use axum::http::header::COOKIE;
use chrono::{Duration, Utc};

pub const KEY_TYPE_ACCOUNT: u8 = 1;
pub const KEY_TYPE_APPLICATION: u8 = 2;

pub const ACL_READ: u8 = 1;
pub const ACL_WRITE: u8 = 2;

/// Legacy Pterodactyl prefixes are still accepted for existing keys.
const LEGACY_CLIENT_KEY_PREFIX: &str = "ptlc_";
const LEGACY_APPLICATION_KEY_PREFIX: &str = "ptla_";

#[derive(Debug, Clone)]
pub struct AuthContext {
    pub user: UserRow,
    pub key: ApiKeyRow,
}

impl AuthContext {
    /// Mirrors `AdminAcl::check()`: account keys bypass ACL; application keys use `r_*` columns.
    pub fn can(&self, resource: &str, permission: u8) -> bool {
        if self.key.key_type == KEY_TYPE_ACCOUNT {
            return true;
        }
        let value = match resource {
            "servers" => self.key.r_servers,
            "nodes" => self.key.r_nodes,
            "allocations" => self.key.r_allocations,
            "users" => self.key.r_users,
            "locations" => self.key.r_locations,
            "nests" => self.key.r_nests,
            "eggs" => self.key.r_eggs,
            "database_hosts" => self.key.r_database_hosts,
            "server_databases" => self.key.r_server_databases,
            _ => 0,
        };
        value & permission == permission
    }

    /// Application keys may only manage root administrators with write access to every resource.
    pub fn can_manage_admins(&self) -> bool {
        if self.key.key_type == KEY_TYPE_ACCOUNT {
            return true;
        }
        [
            self.key.r_servers,
            self.key.r_nodes,
            self.key.r_allocations,
            self.key.r_users,
            self.key.r_locations,
            self.key.r_nests,
            self.key.r_eggs,
            self.key.r_database_hosts,
            self.key.r_server_databases,
        ]
        .iter()
        .all(|value| value & ACL_WRITE == ACL_WRITE)
    }
}

pub fn bearer_token_from_headers(headers: &HeaderMap) -> Option<String> {
    headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn bearer_token(parts: &Parts) -> Option<String> {
    bearer_token_from_headers(&parts.headers)
}

fn request_ip(parts: &Parts) -> String {
    if let Some(forwarded) = parts.headers.get("x-forwarded-for").and_then(|value| value.to_str().ok()) {
        if let Some(first) = forwarded.split(',').next() {
            let trimmed = first.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    parts
        .extensions
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|info| info.0.ip().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string())
}

async fn load_api_key(state: &AppState, identifier: &str) -> Result<Option<ApiKeyRow>, crate::db::DbError> {
    let cache_key = format!("apikey:{identifier}");
    if let Some(row) = state.cache.get_json::<ApiKeyRow>(&cache_key).await {
        return Ok(Some(row));
    }
    let row = state.db.get_api_key_by_identifier(identifier).await?;
    if let Some(row) = &row {
        state.cache.set_json(&cache_key, row).await;
    }
    Ok(row)
}

async fn load_user(state: &AppState, id: u32) -> Result<Option<UserRow>, crate::db::DbError> {
    let cache_key = format!("user:{id}");
    if let Some(row) = state.cache.get_json::<UserRow>(&cache_key).await {
        return Ok(Some(row));
    }
    let row = state.db.get_user_by_id(id).await?;
    if let Some(row) = &row {
        state.cache.set_json(&cache_key, row).await;
    }
    Ok(row)
}

/// Return the key type a 16-char identifier prefix belongs to.
/// `floudc_` and legacy `ptlc_` are client keys; `flouda_` and legacy `ptla_` are application keys.
pub fn prefix_key_type(identifier: &str) -> Option<u8> {
    if identifier.starts_with(CLIENT_KEY_PREFIX) || identifier.starts_with(LEGACY_CLIENT_KEY_PREFIX) {
        Some(KEY_TYPE_ACCOUNT)
    } else if identifier.starts_with(APPLICATION_KEY_PREFIX)
        || identifier.starts_with(LEGACY_APPLICATION_KEY_PREFIX)
    {
        Some(KEY_TYPE_APPLICATION)
    } else {
        None
    }
}

async fn authenticate(parts: &Parts, state: &AppState) -> Result<AuthContext, ApiError> {
    let token = bearer_token(parts).ok_or_else(ApiError::unauthenticated)?;
    // Laravel keys are `identifier(16) . secret(32)`, where the identifier holds the prefix.
    let (identifier, secret) = token
        .get(..crate::crypto::API_KEY_IDENTIFIER_LENGTH)
        .zip(token.get(crate::crypto::API_KEY_IDENTIFIER_LENGTH..))
        .ok_or_else(ApiError::unauthenticated)?;
    let expected_type = prefix_key_type(identifier).ok_or_else(ApiError::unauthenticated)?;

    let key = load_api_key(state, identifier)
        .await?
        .ok_or_else(ApiError::unauthenticated)?;

    // Refuse a token whose prefix family does not match the stored key type.
    if key.key_type != expected_type {
        return Err(ApiError::unauthenticated());
    }

    let decrypted = decrypt_laravel(&key.token, &state.config.app_key)
        .map_err(|error| ApiError::internal(format!("api key decrypt failed: {error}")))?;
    if !constant_time_eq(decrypted.as_bytes(), secret.as_bytes()) {
        return Err(ApiError::unauthenticated());
    }

    if let Some(expires_at) = key.expires_at {
        if expires_at < Utc::now() {
            return Err(ApiError::unauthenticated());
        }
    }

    if let Some(raw_allowed) = &key.allowed_ips {
        if !raw_allowed.trim().is_empty() {
            let allowed: Vec<String> = serde_json::from_str(raw_allowed).unwrap_or_default();
            let ip = request_ip(parts);
            if !allowed.is_empty() && !ip_allowed(&ip, &allowed) {
                return Err(ApiError::forbidden(format!(
                    "This IP address ({ip}) does not have permission to access the API using these credentials."
                )));
            }
        }
    }

    let user = load_user(state, key.user_id)
        .await?
        .ok_or_else(ApiError::unauthenticated)?;

    Ok(AuthContext { user, key })
}

/// Extractor for `/api/client/*`: requires a client API key (account key).
pub struct ClientAuth(pub AuthContext);

#[axum::async_trait]
impl FromRequestParts<AppState> for ClientAuth {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let context = authenticate(parts, state).await?;
        if context.key.key_type == KEY_TYPE_APPLICATION {
            return Err(ApiError::forbidden(
                "You are attempting to use an application API key on an endpoint that requires a client API key.",
            ));
        }
        Ok(ClientAuth(context))
    }
}

/// Extractor for `/api/application/*`: requires a root administrator (application or account key).
pub struct ApplicationAuth(pub AuthContext);

#[axum::async_trait]
impl FromRequestParts<AppState> for ApplicationAuth {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let context = authenticate(parts, state).await?;
        if !context.user.root_admin {
            return Err(ApiError::forbidden(
                "This account does not have permission to access the API.",
            ));
        }
        Ok(ApplicationAuth(context))
    }
}

// ---------- Opaque `floud_` user tokens (login/signup) ----------

/// Issue a new opaque user token. Only the SHA-256 hash is stored; the plaintext is returned once.
pub async fn create_user_token(state: &AppState, user_id: u32) -> ApiResult<(String, i64)> {
    let (token, hash) = generate_user_token();
    let ttl = state.config.auth_token_ttl_seconds.max(60);
    let expires_at = Utc::now() + Duration::seconds(ttl);
    state.db.create_user_token(user_id, &hash, expires_at).await?;
    Ok((token, ttl))
}

/// Resolve an opaque `floud_` token to its user. Missing, unknown or expired tokens are rejected.
pub async fn authenticate_user_token(state: &AppState, token: &str) -> ApiResult<UserRow> {
    if !token.starts_with(USER_TOKEN_PREFIX) {
        return Err(ApiError::unauthenticated());
    }
    let hash = sha256_hex(token);
    let user_id = state
        .db
        .find_user_id_by_token_hash(&hash)
        .await?
        .ok_or_else(ApiError::unauthenticated)?;
    load_user(state, user_id)
        .await?
        .ok_or_else(ApiError::unauthenticated)
}

/// Revoke an opaque `floud_` token. Returns false when the token is unknown.
pub async fn revoke_user_token(state: &AppState, token: &str) -> ApiResult<bool> {
    if !token.starts_with(USER_TOKEN_PREFIX) {
        return Ok(false);
    }
    let hash = sha256_hex(token);
    let removed = state.db.delete_user_token(&hash).await?;
    Ok(removed)
}


pub struct AdminSession(pub UserRow);

#[axum::async_trait]
impl FromRequestParts<AppState> for AdminSession {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let cookie_header = parts.headers.get(COOKIE).and_then(|v| v.to_str().ok()).unwrap_or("");
        let mut session_value = None;
        for part in cookie_header.split(';') {
            let part = part.trim();
            if let Some((name, value)) = part.split_once('=') {
                if name.trim() == "pterodactyl_session" {
                    session_value = Some(value.trim().to_string());
                }
            }
        }
        let value = session_value.ok_or_else(|| ApiError::forbidden("Authentication required."))?;
        let user_id = verify_admin_session(&value, &state.config.app_key).ok_or_else(|| ApiError::forbidden("Authentication required."))?;
        let user = state.db.get_user_by_id(user_id).await?.ok_or_else(|| ApiError::forbidden("Authentication required."))?;
        if !user.root_admin {
            return Err(ApiError::forbidden("You do not have permission to access this resource."));
        }
        Ok(AdminSession(user))
    }
}

pub fn sign_admin_session(user_id: u32, app_key: &[u8]) -> String {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    let expiry = (Utc::now() + Duration::hours(2)).timestamp();
    let payload = format!("{}:{}", user_id, expiry);
    let mut mac = Hmac::<Sha256>::new_from_slice(app_key).expect("hmac");
    mac.update(payload.as_bytes());
    use base64::Engine;
    let sig = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    format!("{}:{}", payload, sig)
}

pub fn verify_admin_session(value: &str, app_key: &[u8]) -> Option<u32> {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    let mut parts = value.splitn(3, ':');
    let user_id: u32 = parts.next()?.parse().ok()?;
    let expiry: i64 = parts.next()?.parse().ok()?;
    let sig = parts.next()?;
    if Utc::now().timestamp() > expiry {
        return None;
    }
    let payload = format!("{}:{}", user_id, expiry);
    let mut mac = Hmac::<Sha256>::new_from_slice(app_key).expect("hmac");
    mac.update(payload.as_bytes());
    use base64::Engine;
    let expected = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    if !constant_time_eq(expected.as_bytes(), sig.as_bytes()) {
        return None;
    }
    Some(user_id)
}

