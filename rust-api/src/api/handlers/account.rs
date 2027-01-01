use crate::api::handlers::{client_server_json, json_object, load_server_view, page_params, query_filter};
use crate::auth::{ClientAuth, KEY_TYPE_ACCOUNT};
use crate::crypto::{
    encrypt_laravel, generate_api_key_identifier, is_valid_ip_or_cidr, random_string,
    API_KEY_SECRET_LENGTH,
};
use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::models::ApiKeyRow;
use crate::resources::{format_time, list_envelope, user_client_resource};
use crate::state::AppState;
use rand::Rng;
use axum::body::Body;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use std::collections::HashMap;

const PERMISSIONS_JSON: &str = include_str!("../../../assets/permissions.json");

/// GET /api/client/permissions — static catalog of subuser permission groups.
pub async fn permissions(_auth: ClientAuth) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(PERMISSIONS_JSON))
        .expect("static permissions response")
}

/// GET /api/client/account
pub async fn index(auth: ClientAuth) -> Json<Value> {
    Json(user_client_resource(&auth.0.user))
}

/// GET /api/client — paginated list of servers the user can access.
pub async fn list_servers(
    State(state): State<AppState>,
    auth: ClientAuth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let (page, per_page) = page_params(&query);
    let filters = db::servers::ClientServerFilters {
        access_type: query.get("type").cloned().filter(|value| !value.is_empty()),
        uuid: query_filter(&query, "uuid"),
        name: query_filter(&query, "name"),
        description: query_filter(&query, "description"),
        external_id: query_filter(&query, "external_id"),
        search: query
            .get("filter[*]")
            .cloned()
            .filter(|value| !value.is_empty()),
        page,
        per_page,
    };
    let (servers, total) = state.db.list_client_servers(
        auth.0.user.id,
        auth.0.user.root_admin,
        &filters,
    )
    .await?;

    let mut data = Vec::with_capacity(servers.len());
    for server in &servers {
        let view = load_server_view(&state, &auth.0, server).await?;
        data.push(client_server_json(&state, &auth.0, server, &view));
    }
    Ok(Json(list_envelope(data, total, per_page, page)))
}


const MAX_ACCOUNT_API_KEYS: u64 = 25;
const MAX_ALLOWED_IPS: usize = 50;

fn allowed_ips_value(raw: &Option<String>) -> Value {
    match raw {
        Some(text) => serde_json::from_str::<Value>(text).unwrap_or(Value::Null),
        None => Value::Null,
    }
}

/// Client API key resource for account keys: Laravel's `ApiKeyResource`.
fn account_api_key_json(row: &ApiKeyRow) -> Value {
    json!({
        "object": "api_key",
        "attributes": {
            "identifier": row.identifier,
            "description": row.memo,
            "allowed_ips": allowed_ips_value(&row.allowed_ips),
            "last_used_at": format_time(row.last_used_at),
            "created_at": format_time(row.created_at),
        }
    })
}

/// GET /api/client/account/api-keys
pub async fn api_keys_index(
    State(state): State<AppState>,
    auth: ClientAuth,
) -> ApiResult<Json<Value>> {
    let keys = state.db.list_account_api_keys(auth.0.user.id).await?;
    let data: Vec<Value> = keys.iter().map(account_api_key_json).collect();
    Ok(Json(json!({ "object": "list", "data": data })))
}

/// POST /api/client/account/api-keys — creates a `floudc_` client key (full token = identifier + secret).
pub async fn api_keys_store(
    State(state): State<AppState>,
    auth: ClientAuth,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Response> {
    let body = json_object(payload)?;

    let description = match body.get("description") {
        Some(Value::String(value)) if !value.is_empty() => {
            if value.chars().count() > 500 {
                return Err(ApiError::validation(
                    "The description may not be greater than 500 characters.",
                ));
            }
            value.clone()
        }
        Some(Value::String(_)) | Some(Value::Null) | None => {
            return Err(ApiError::validation("The description field is required."));
        }
        Some(_) => {
            return Err(ApiError::validation("The description field must be a string."));
        }
    };

    let allowed_ips: Option<Vec<String>> = match body.get("allowed_ips") {
        None | Some(Value::Null) => None,
        Some(Value::Array(items)) => {
            if items.len() > MAX_ALLOWED_IPS {
                return Err(ApiError::validation(
                    "The allowed ips may not have more than 50 items.",
                ));
            }
            let mut parsed = Vec::with_capacity(items.len());
            for (index, item) in items.iter().enumerate() {
                let Some(text) = item.as_str() else {
                    return Err(ApiError::validation(format!(
                        "The allowed ips.{index} field must be a string."
                    )));
                };
                if !is_valid_ip_or_cidr(text) {
                    return Err(ApiError::validation(format!(
                        "\"{text}\" is not a valid IP address or CIDR range."
                    )));
                }
                parsed.push(text.to_string());
            }
            Some(parsed)
        }
        Some(_) => {
            return Err(ApiError::validation("The allowed ips field must be a list."));
        }
    };

    if state.db.count_account_api_keys(auth.0.user.id).await? >= MAX_ACCOUNT_API_KEYS {
        return Err(ApiError::api(
            StatusCode::BAD_REQUEST,
            "DisplayException",
            "You have reached the account limit for number of API keys.",
        ));
    }

    let identifier = generate_api_key_identifier(KEY_TYPE_ACCOUNT);
    let secret = random_string(API_KEY_SECRET_LENGTH);
    let encrypted = encrypt_laravel(&secret, &state.config.app_key)
        .map_err(|error| ApiError::internal(format!("api key encrypt failed: {error}")))?;
    let allowed_json = allowed_ips
        .as_ref()
        .map(|list| serde_json::to_string(list).expect("serializable ip list"));
    let row = state
        .db
        .insert_account_api_key(
            auth.0.user.id,
            &identifier,
            &encrypted,
            &description,
            allowed_json.as_deref(),
        )
        .await?;
    state.cache.clear().await;

    let mut resource = account_api_key_json(&row);
    resource["meta"] = json!({ "secret_token": secret });
    Ok(Json(resource).into_response())
}

/// DELETE /api/client/account/api-keys/{identifier}
pub async fn api_keys_delete(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
) -> ApiResult<Response> {
    let removed = state
        .db
        .delete_account_api_key(auth.0.user.id, &identifier)
        .await?;
    if !removed {
        return Err(ApiError::not_found("api key not found"));
    }
    state.cache.clear().await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// PUT /api/client/account/email
pub async fn update_email(
    State(state): State<AppState>,
    auth: ClientAuth,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Response> {
    let body = json_object(payload)?;
    let password = body.get("password").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let email = body.get("email").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if email.trim().is_empty() { return Err(ApiError::validation("The email field is required.")); }
    let mut user = auth.0.user.clone();
    if !bcrypt::verify(&password, &user.password).unwrap_or(false) {
        return Err(ApiError::validation("The password provided was invalid for this account."));
    }
    user.email = email.trim().to_string();
    state.db.save_user(&user).await?;
    state.cache.clear().await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// PUT /api/client/account/password
pub async fn update_password(
    State(state): State<AppState>,
    auth: ClientAuth,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Response> {
    let body = json_object(payload)?;
    let current = body.get("current_password").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let newpw = body.get("password").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let confirm = body.get("password_confirmation").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if newpw.is_empty() { return Err(ApiError::validation("The password field is required.")); }
    if newpw != confirm { return Err(ApiError::validation("The password confirmation does not match.")); }
    let mut user = auth.0.user.clone();
    if !bcrypt::verify(&current, &user.password).unwrap_or(false) {
        return Err(ApiError::validation("The password provided was invalid for this account."));
    }
    let hash = bcrypt::hash(&newpw, state.config.bcrypt_rounds).map_err(ApiError::internal)?;
    user.password = hash;
    state.db.save_user(&user).await?;
    state.cache.clear().await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// POST /api/client/account/two-factor (setup index is GET but Laravel uses GET /two-factor)
pub async fn two_factor_index(
    State(state): State<AppState>,
    auth: ClientAuth,
) -> ApiResult<Json<Value>> {
    let user = &auth.0.user;
    if user.use_totp {
        return Err(ApiError::validation("Two-factor authentication is already enabled on this account."));
    }
    // generate secret
    const CHARS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut secret = String::new();
    for _ in 0..32 {
        let idx = rand::thread_rng().gen_range(0..CHARS.len());
        secret.push(CHARS.chars().nth(idx).unwrap());
    }
    let encrypted = crate::crypto::encrypt_laravel(&secret, &state.config.app_key).map_err(ApiError::internal)?;
    state.db.update_user_totp(user.id, Some(&encrypted), false).await?;
    let company = "Pterodactyl".to_string();
    let url = format!(
        "otpauth://totp/{}:{}?secret={}&issuer={}",
        &company,
        &user.email,
        &secret,
        &company
    );
    Ok(Json(json!({"data": {"image_url_data": url, "secret": secret}})))
}

pub async fn two_factor_store(
    State(state): State<AppState>,
    auth: ClientAuth,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let user = &auth.0.user;
    let body = json_object(payload)?;
    let password = body.get("password").and_then(|v| v.as_str()).unwrap_or("");
    let code = body.get("code").and_then(|v| v.as_str()).unwrap_or("");
    if !bcrypt::verify(password, &user.password).unwrap_or(false) {
        return Err(ApiError::validation("The password provided was invalid for this account."));
    }
    // fetch secret from db? user.totp_secret may be stale; reload not needed since auth user loaded at request
    let encrypted = user.totp_secret.as_ref().ok_or_else(|| ApiError::validation("Two-factor authentication is not set up."))?;
    let secret = crate::crypto::decrypt_laravel(encrypted, &state.config.app_key).map_err(ApiError::internal)?;
    // verify TOTP
    let secret_bytes = crate::crypto::base32_upper_decode(&secret).ok_or_else(|| ApiError::validation("Invalid secret."))?;
    let now = chrono::Utc::now().timestamp() as u64;
    let counter = now / 30;
    let mut ok = false;
    for c in (counter.saturating_sub(4))..=(counter + 4) {
        if totp_code(&secret_bytes, c) == code {
            ok = true;
            break;
        }
    }
    if !ok {
        return Err(ApiError::validation("The two-factor authentication token is invalid."));
    }
    // generate recovery tokens
    let mut tokens = Vec::new();
    let mut hashed = Vec::new();
    for _ in 0..10 {
        let t = crate::crypto::random_string(10);
        hashed.push(bcrypt::hash(&t, state.config.bcrypt_rounds).map_err(ApiError::internal)?);
        tokens.push(t);
    }
    state.db.replace_recovery_tokens(user.id, &hashed).await?;
    state.db.update_user_totp(user.id, Some(encrypted), true).await?;
    Ok(Json(json!({"object":"recovery_tokens","attributes":{"tokens": tokens}})))
}

pub async fn two_factor_delete(
    State(state): State<AppState>,
    auth: ClientAuth,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<StatusCode> {
    let user = &auth.0.user;
    let body = json_object(payload)?;
    let password = body.get("password").and_then(|v| v.as_str()).unwrap_or("");
    if !bcrypt::verify(password, &user.password).unwrap_or(false) {
        return Err(ApiError::validation("The password provided was invalid for this account."));
    }
    state.db.delete_recovery_tokens(user.id).await?;
    state.db.update_user_totp(user.id, None, false).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn totp_code(secret: &[u8], counter: u64) -> String {
    use hmac::{Hmac, Mac};
    use sha1::Sha1;
    let mut mac = Hmac::<Sha1>::new_from_slice(secret).unwrap();
    mac.update(&counter.to_be_bytes());
    let result = mac.finalize().into_bytes();
    let offset = (result[19] & 0x0f) as usize;
    let code = ((u32::from(result[offset]) & 0x7f) << 24)
        | (u32::from(result[offset + 1]) << 16)
        | (u32::from(result[offset + 2]) << 8)
        | u32::from(result[offset + 3]);
    format!("{:06}", code % 1_000_000)
}

/// SSH keys
pub async fn ssh_keys_index(
    State(state): State<AppState>,
    auth: ClientAuth,
) -> ApiResult<Json<Value>> {
    let keys = state.db.list_ssh_keys(auth.0.user.id).await?;
    let data: Vec<Value> = keys.iter().map(|k| json!({
        "id": k.id,
        "name": k.name,
        "fingerprint": k.fingerprint,
        "public_key": k.public_key,
        "created_at": k.created_at,
    })).collect();
    Ok(Json(json!({"object":"list","data": data})))
}

pub async fn ssh_keys_store(
    State(state): State<AppState>,
    auth: ClientAuth,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let body = json_object(payload)?;
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let public_key = body.get("public_key").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let fingerprint = body.get("fingerprint").and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or_else(|| crate::crypto::sha256_hex(&public_key));
    let key = state.db.create_ssh_key(auth.0.user.id, &name, &public_key, &fingerprint).await?;
    Ok(Json(json!({"id": key.id, "name": key.name, "fingerprint": key.fingerprint})))
}

pub async fn ssh_keys_delete(
    State(state): State<AppState>,
    auth: ClientAuth,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<StatusCode> {
    let body = json_object(payload)?;
    let fingerprint = body.get("fingerprint").and_then(|v| v.as_str()).unwrap_or("");
    if !fingerprint.is_empty() {
        let keys = state.db.list_ssh_keys(auth.0.user.id).await?;
        if let Some(key) = keys.into_iter().find(|k| k.fingerprint == fingerprint) {
            state.db.delete_ssh_key(auth.0.user.id, key.id).await?;
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Activity
pub async fn activity_index(
    State(state): State<AppState>,
    auth: ClientAuth,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let page: u32 = params.get("page").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
    let per_page: u32 = params.get("per_page").and_then(|v| v.parse().ok()).unwrap_or(25).clamp(1,100);
    let rows = state.db.list_activity(auth.0.user.id, page, per_page).await?;
    let data: Vec<Value> = rows.iter().map(|r| json!({
        "object": "activity_log",
        "attributes": {
            "id": crate::crypto::sha256_hex(&r.id.to_string()),
            "batch": r.batch,
            "event": r.event,
            "is_api": r.api_key_id.unwrap_or(0) > 0,
            "ip": r.ip,
            "description": r.description,
            "properties": serde_json::from_str::<Value>(&r.properties).unwrap_or_else(|_| json!({})),
            "has_additional_metadata": false,
            "timestamp": r.timestamp,
        }
    })).collect();
    Ok(Json(json!({"object":"list","data": data})))
}
