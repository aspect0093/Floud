use crate::api::handlers::json_object;
use crate::auth::{
    authenticate_user_token, bearer_token_from_headers, create_user_token, revoke_user_token,
};
use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::resources::jwt_user_resource;
use crate::state::AppState;
use axum::extract::rejection::JsonRejection;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};

async fn hash_password(rounds: u32, password: String) -> ApiResult<String> {
    tokio::task::spawn_blocking(move || bcrypt::hash(password, rounds))
        .await
        .map_err(ApiError::internal)?
        .map_err(ApiError::internal)
}

async fn verify_password(password: String, hash: String) -> ApiResult<bool> {
    tokio::task::spawn_blocking(move || bcrypt::verify(password, &hash))
        .await
        .map_err(ApiError::internal)?
        .map_err(ApiError::internal)
}

fn string_field(map: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    map.get(key)
        .and_then(|value| value.as_str())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// POST /auth/login — login by email or username, returns an opaque `floud_` token.
pub async fn login(
    State(state): State<AppState>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Response> {
    let body = json_object(payload)?;
    let login = string_field(&body, "email")
        .or_else(|| string_field(&body, "username"))
        .or_else(|| string_field(&body, "login"))
        .ok_or_else(|| ApiError::validation("The email field is required."))?;
    let password =
        string_field(&body, "password").ok_or_else(|| ApiError::validation("The password field is required."))?;

    let user = match state.db.get_user_by_login(&login).await? {
        Some(user) => user,
        None => {
            return Err(ApiError::api(
                StatusCode::UNAUTHORIZED,
                "InvalidCredentialsException",
                "These credentials do not match our records.",
            ))
        }
    };
    if !verify_password(password, user.password.clone()).await? {
        return Err(ApiError::api(
            StatusCode::UNAUTHORIZED,
            "InvalidCredentialsException",
            "These credentials do not match our records.",
        ));
    }
    let (token, expires_in) = create_user_token(&state, user.id).await?;
    Ok(Json(json!({
        "access_token": token,
        "token_type": "Bearer",
        "expires_in": expires_in,
    }))
    .into_response())
}

/// POST /auth/register — create a standard (non-admin) user and return an opaque `floud_` token.
pub async fn register(
    State(state): State<AppState>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Response> {
    let body = json_object(payload)?;
    let username = string_field(&body, "username")
        .map(|value| value.to_ascii_lowercase())
        .ok_or_else(|| ApiError::validation("The username field is required."))?;
    let email = string_field(&body, "email").ok_or_else(|| ApiError::validation("The email field is required."))?;
    let password =
        string_field(&body, "password").ok_or_else(|| ApiError::validation("The password field is required."))?;
    if !email.contains('@') {
        return Err(ApiError::validation("The email must be a valid email address."));
    }
    if password.len() < 8 {
        return Err(ApiError::validation(
            "The password must be at least 8 characters.",
        ));
    }
    if state.db.email_exists(&email, None).await? {
        return Err(ApiError::validation("The email has already been taken."));
    }
    if state.db.username_exists(&username, None).await? {
        return Err(ApiError::validation("The username has already been taken."));
    }

    let password_hash = hash_password(state.config.bcrypt_rounds, password).await?;
    let user = state.db.create_user(
        &db::users::NewUser {
            external_id: None,
            username,
            email,
            name_first: None,
            name_last: None,
            password_hash,
            language: "en".to_string(),
            root_admin: false,
        },
    )
    .await?;
    state.cache.clear().await;
    let (token, expires_in) = create_user_token(&state, user.id).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "access_token": token,
            "token_type": "Bearer",
            "expires_in": expires_in,
        })),
    )
        .into_response())
}

fn require_bearer(headers: &HeaderMap) -> ApiResult<String> {
    bearer_token_from_headers(headers).ok_or_else(ApiError::unauthenticated)
}

/// GET /auth/me — returns the user behind an opaque `floud_` token issued by /auth/login or /auth/register.
pub async fn me(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let token = require_bearer(&headers)?;
    let user = authenticate_user_token(&state, &token).await?;
    Ok(Json(jwt_user_resource(&user)))
}

/// POST /auth/logout — revokes the current opaque `floud_` token.
pub async fn logout(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    let token = require_bearer(&headers)?;
    // Only an existing, non-expired token can be logged out.
    authenticate_user_token(&state, &token).await?;
    revoke_user_token(&state, &token).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}


/// POST /auth/panel/login — session login for root administrators (sets a signed cookie).
pub async fn panel_login(
    State(state): State<AppState>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Response> {
    let body = json_object(payload)?;
    let login = string_field(&body, "email")
        .or_else(|| string_field(&body, "username"))
        .or_else(|| string_field(&body, "login"))
        .ok_or_else(|| ApiError::validation("The email field is required."))?;
    let password =
        string_field(&body, "password").ok_or_else(|| ApiError::validation("The password field is required."))?;
    let user = state.db.get_user_by_login(&login).await?.ok_or_else(|| ApiError::api(StatusCode::UNAUTHORIZED, "InvalidCredentialsException", "These credentials do not match our records."))?;
    if !verify_password(password, user.password.clone()).await? {
        return Err(ApiError::api(StatusCode::UNAUTHORIZED, "InvalidCredentialsException", "These credentials do not match our records."));
    }
    if !user.root_admin {
        return Err(ApiError::forbidden("You do not have permission to access this resource."));
    }
    let cookie = crate::auth::sign_admin_session(user.id, &state.config.app_key);
    let mut response = Json(json!({"data": {"id": user.id, "username": user.username}})).into_response();
    response.headers_mut().insert(
        axum::http::header::SET_COOKIE,
        format!("pterodactyl_session={}; HttpOnly; Path=/; SameSite=Lax", cookie).parse().unwrap(),
    );
    Ok(response)
}

/// POST /auth/panel/logout — clear the signed session cookie.
pub async fn panel_logout() -> Response {
    let mut response = StatusCode::NO_CONTENT.into_response();
    response.headers_mut().insert(
        axum::http::header::SET_COOKIE,
        "pterodactyl_session=; HttpOnly; Path=/; Max-Age=0; SameSite=Lax".parse().unwrap(),
    );
    response
}
