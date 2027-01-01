use crate::api::handlers::{json_object, page_params, query_filter};
use crate::auth::{ApplicationAuth, ACL_READ, ACL_WRITE};
use crate::crypto::random_string;
use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::resources::{list_envelope, user_app_resource};
use crate::state::AppState;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{Map, Value};
use std::collections::HashMap;

fn require_read(auth: &ApplicationAuth) -> ApiResult<()> {
    if !auth.0.can("users", ACL_READ) {
        return Err(ApiError::unauthorized_action());
    }
    Ok(())
}

fn require_write(auth: &ApplicationAuth) -> ApiResult<()> {
    if !auth.0.can("users", ACL_WRITE) {
        return Err(ApiError::unauthorized_action());
    }
    Ok(())
}

pub async fn hash_password(rounds: u32, password: String) -> ApiResult<String> {
    tokio::task::spawn_blocking(move || bcrypt::hash(password, rounds))
        .await
        .map_err(ApiError::internal)?
        .map_err(ApiError::internal)
}

fn valid_email(value: &str) -> bool {
    if value.len() > 191 || value.contains(' ') {
        return false;
    }
    match value.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty()
                && !domain.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        }
        None => false,
    }
}

fn normalize_username(value: &str) -> ApiResult<String> {
    let username = value.trim().to_ascii_lowercase();
    let bytes = username.as_bytes();
    let valid_chars = bytes
        .iter()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'));
    let valid_edges = bytes.len() >= 3
        && bytes[0].is_ascii_alphanumeric()
        && bytes[bytes.len() - 1].is_ascii_alphanumeric();
    if username.len() > 191 || !valid_chars || !valid_edges {
        return Err(ApiError::validation(
            "The username must start and end with alpha-numeric characters and contain only letters, numbers, dashes, underscores, and periods.",
        ));
    }
    Ok(username)
}

fn string_value(map: &Map<String, Value>, key: &str) -> ApiResult<Option<String>> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(ApiError::validation(format!(
            "The {} field must be a string.",
            key.replace('_', " ")
        ))),
    }
}

fn bool_value(map: &Map<String, Value>, key: &str) -> ApiResult<Option<bool>> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(Value::Number(number)) => Ok(Some(number.as_i64().unwrap_or(0) != 0)),
        Some(_) => Err(ApiError::validation(format!(
            "The {} field must be true or false.",
            key.replace('_', " ")
        ))),
    }
}

fn require_text(map: &Map<String, Value>, key: &str, label: &str) -> ApiResult<String> {
    match string_value(map, key)? {
        Some(value) if !value.trim().is_empty() => Ok(value.trim().to_string()),
        _ => Err(ApiError::validation(format!(
            "The {label} field is required."
        ))),
    }
}

/// GET /api/application/users
pub async fn index(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    require_read(&auth)?;
    let (page, per_page) = page_params(&query);
    let filters = db::users::UserFilters {
        email: query_filter(&query, "email"),
        uuid: query_filter(&query, "uuid"),
        username: query_filter(&query, "username"),
        external_id: query_filter(&query, "external_id"),
        sort: query.get("sort").cloned().unwrap_or_default(),
        page,
        per_page,
    };
    let (users, total) = state.db.list_users(&filters).await?;
    let data = users.iter().map(|user| user_app_resource(user, false)).collect();
    Ok(Json(list_envelope(data, total, per_page, page)))
}

/// GET /api/application/users/{user}
pub async fn view(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Path(user_id): Path<String>,
) -> ApiResult<Json<Value>> {
    require_read(&auth)?;
    let id: u32 = user_id
        .parse()
        .map_err(|_| ApiError::not_found("The requested user could not be found."))?;
    let user = state.db.get_user_by_id(id)
        .await?
        .ok_or_else(|| ApiError::not_found("The requested user could not be found."))?;
    Ok(Json(user_app_resource(&user, true)))
}

/// POST /api/application/users
pub async fn store(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Response> {
    require_write(&auth)?;
    let body = json_object(payload)?;

    let email = require_text(&body, "email", "email")?;
    if !valid_email(&email) {
        return Err(ApiError::validation("The email must be a valid email address."));
    }
    let username = normalize_username(&require_text(&body, "username", "username")?)?;
    let first_name = require_text(&body, "first_name", "first name")?;
    let last_name = require_text(&body, "last_name", "last name")?;
    if first_name.len() > 191 || last_name.len() > 191 || email.len() > 191 {
        return Err(ApiError::validation("The given data was invalid."));
    }

    let root_admin = bool_value(&body, "root_admin")?.unwrap_or(false);
    if root_admin && !auth.0.can_manage_admins() {
        return Err(ApiError::unauthorized_action());
    }

    let external_id = string_value(&body, "external_id")?
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    if let Some(value) = &external_id {
        if value.len() > 191 {
            return Err(ApiError::validation(
                "The third party identifier must not be greater than 191 characters.",
            ));
        }
        if state.db.external_id_exists(value, None).await? {
            return Err(ApiError::validation(
                "The third party identifier has already been taken.",
            ));
        }
    }

    let language = string_value(&body, "language")?
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "en".to_string());
    if language.len() > 5 {
        return Err(ApiError::validation("The selected language is invalid."));
    }

    let password = string_value(&body, "password")?.filter(|value| !value.trim().is_empty());
    if let Some(password) = &password {
        if password.len() < 8 {
            return Err(ApiError::validation(
                "The password must be at least 8 characters.",
            ));
        }
    }

    if state.db.email_exists(&email, None).await? {
        return Err(ApiError::validation("The email has already been taken."));
    }
    if state.db.username_exists(&username, None).await? {
        return Err(ApiError::validation("The username has already been taken."));
    }

    let plain_password = password.unwrap_or_else(|| random_string(30));
    let password_hash = hash_password(state.config.bcrypt_rounds, plain_password).await?;
    let user = state.db.create_user(
        &db::users::NewUser {
            external_id,
            username,
            email,
            name_first: Some(first_name),
            name_last: Some(last_name),
            password_hash,
            language,
            root_admin,
        },
    )
    .await?;
    state.cache.clear().await;

    let mut resource = user_app_resource(&user, true);
    if let Some(map) = resource.as_object_mut() {
        map.insert(
            "meta".into(),
            serde_json::json!({
                "resource": format!("{}/api/application/users/{}", state.config.app_url, user.id)
            }),
        );
    }
    Ok((StatusCode::CREATED, Json(resource)).into_response())
}

/// PATCH /api/application/users/{user}
pub async fn update(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Path(user_id): Path<String>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    require_write(&auth)?;
    let body = json_object(payload)?;
    let id: u32 = user_id
        .parse()
        .map_err(|_| ApiError::not_found("The requested user could not be found."))?;
    let mut user = state.db.get_user_by_id(id)
        .await?
        .ok_or_else(|| ApiError::not_found("The requested user could not be found."))?;

    if user.root_admin && !auth.0.can_manage_admins() {
        return Err(ApiError::unauthorized_action());
    }

    if let Some(value) = string_value(&body, "email")? {
        let email = value.trim().to_string();
        if email.is_empty() {
            return Err(ApiError::validation("The email field is required."));
        }
        if !valid_email(&email) {
            return Err(ApiError::validation("The email must be a valid email address."));
        }
        if state.db.email_exists(&email, Some(id)).await? {
            return Err(ApiError::validation("The email has already been taken."));
        }
        user.email = email;
    }

    if let Some(value) = string_value(&body, "username")? {
        let username = normalize_username(&value)?;
        if state.db.username_exists(&username, Some(id)).await? {
            return Err(ApiError::validation("The username has already been taken."));
        }
        user.username = username;
    }

    if let Some(value) = string_value(&body, "first_name")? {
        if !value.trim().is_empty() {
            user.name_first = Some(value.trim().to_string());
        }
    }
    if let Some(value) = string_value(&body, "last_name")? {
        if !value.trim().is_empty() {
            user.name_last = Some(value.trim().to_string());
        }
    }
    if let Some(value) = string_value(&body, "language")? {
        if !value.trim().is_empty() {
            user.language = value.trim().to_string();
        }
    }
    if let Some(value) = string_value(&body, "password")? {
        if !value.trim().is_empty() {
            if value.len() < 8 {
                return Err(ApiError::validation(
                    "The password must be at least 8 characters.",
                ));
            }
            user.password = hash_password(state.config.bcrypt_rounds, value).await?;
        }
    }
    if body.contains_key("external_id") {
        let value = string_value(&body, "external_id")?;
        match value.map(|text| text.trim().to_string()).filter(|text| !text.is_empty()) {
            Some(external_id) => {
                if external_id.len() > 191 {
                    return Err(ApiError::validation(
                        "The third party identifier must not be greater than 191 characters.",
                    ));
                }
                if state.db.external_id_exists(&external_id, Some(id)).await? {
                    return Err(ApiError::validation(
                        "The third party identifier has already been taken.",
                    ));
                }
                user.external_id = Some(external_id);
            }
            None => user.external_id = None,
        }
    }
    if let Some(root_admin) = bool_value(&body, "root_admin")? {
        if root_admin && !auth.0.can_manage_admins() {
            return Err(ApiError::unauthorized_action());
        }
        user.root_admin = root_admin;
    }

    let user = state.db.save_user(&user).await?;
    state.cache.clear().await;
    Ok(Json(user_app_resource(&user, true)))
}

/// DELETE /api/application/users/{user}
pub async fn delete(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Path(user_id): Path<String>,
) -> ApiResult<Response> {
    require_write(&auth)?;
    let id: u32 = user_id
        .parse()
        .map_err(|_| ApiError::not_found("The requested user could not be found."))?;
    let user = state.db.get_user_by_id(id)
        .await?
        .ok_or_else(|| ApiError::not_found("The requested user could not be found."))?;
    if user.root_admin && !auth.0.can_manage_admins() {
        return Err(ApiError::unauthorized_action());
    }
    if user.id == auth.0.user.id {
        return Err(ApiError::conflict("You cannot delete your own account."));
    }
    state.db.delete_user(id).await?;
    state.cache.clear().await;
    Ok(StatusCode::NO_CONTENT.into_response())
}


/// GET /api/application/users/external/{external_id}
pub async fn external_view(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Path(external_id): Path<String>,
) -> ApiResult<Json<Value>> {
    require_read(&auth)?;
    let user = state
        .db
        .get_user_by_external_id(&external_id)
        .await?
        .ok_or_else(|| ApiError::not_found("The requested user could not be found."))?;
    Ok(Json(user_app_resource(&user, false)))
}
