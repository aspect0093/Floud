use crate::auth::{AuthService, LoginRequest, RegisterRequest};
use crate::db::repo::UserRepository;
use crate::error::{AppError, AppResult};
use crate::models::UserResource;
use crate::state::AppState;
use axum::{
    extract::State,
    http::StatusCode,
    response::Json,
};
use validator::Validate;

/// POST /auth/login  (mirrors Auth\LoginController)
pub async fn login(
    State(state): State<AppState>,
    Json(payload): Json<LoginRequest>,
) -> AppResult<Json<crate::models::TokenResponse>> {
    payload.validate().map_err(|e| AppError::Validation(e.to_string()))?;

    let user = match state.db_driver {
        crate::state::DbDriver::Sql => {
            let repo = crate::db::repo::user::SqlUserRepository::new(
                state.sql_pool.ok_or_else(|| AppError::Database("sql pool not configured".into()))?,
            );
            repo.find_by_email(&payload.email).await?
        }
        crate::state::DbDriver::Mongo => {
            let repo = crate::db::repo::mongo_user::MongoUserRepository::new(
                state.mongo.ok_or_else(|| AppError::MongoDb("mongo client not configured".into()))?,
                state.config.mongodb_database.clone(),
            );
            repo.find_by_email(&payload.email).await?
        }
    };

    let user = user.ok_or_else(|| AppError::Unauthorized("invalid credentials".into()))?;
    let password_hash = user.password.ok_or_else(|| AppError::Unauthorized("invalid credentials".into()))?;
    let auth = AuthService::new(state.config.clone());
    if !auth.verify_password(&payload.password, &password_hash)? {
        return Err(AppError::Unauthorized("invalid credentials".into()));
    }

    // Mirror the panel's login activity / last-login bump.
    let _ = repo.increment_login(&user.id.to_string()).await;

    let token = auth.issue_access_token(&user)?;
    Ok(Json(auth.build_token_response(&token, &user)))
}

/// POST /auth/register  (mirrors client registration)
pub async fn register(
    State(state): State<AppState>,
    Json(payload): Json<RegisterRequest>,
) -> AppResult<Json<crate::models::TokenResponse>> {
    payload.validate().map_err(|e| AppError::Validation(e.to_string()))?;

    match state.db_driver {
        crate::state::DbDriver::Sql => {
            let repo = crate::db::repo::user::SqlUserRepository::new(
                state.sql_pool.ok_or_else(|| AppError::Database("sql pool not configured".into()))?,
            );
            if repo.find_by_email(&payload.email).await?.is_some() {
                return Err(AppError::AlreadyExists("email already registered".into()));
            }
            let auth = AuthService::new(state.config.clone());
            let hash = auth.hash_password(&payload.password)?;
            let user = repo.create(&crate::models::NewUser {
                username: payload.username.clone(),
                email: payload.email.clone(),
                password: hash,
                name_first: None,
                name_last: None,
                language: None,
                root_admin: Some(false),
            })?;
            let token = auth.issue_access_token(&user)?;
            Ok(Json(auth.build_token_response(&token, &user)))
        }
        crate::state::DbDriver::Mongo => {
            let repo = crate::db::repo::mongo_user::MongoUserRepository::new(
                state.mongo.ok_or_else(|| AppError::MongoDb("mongo client not configured".into()))?,
                state.config.mongodb_database.clone(),
            );
            if repo.find_by_email(&payload.email).await?.is_some() {
                return Err(AppError::AlreadyExists("email already registered".into()));
            }
            let auth = AuthService::new(state.config.clone());
            let hash = auth.hash_password(&payload.password)?;
            let user = repo.create(&crate::models::NewUser {
                username: payload.username.clone(),
                email: payload.email.clone(),
                password: hash,
                name_first: None,
                name_last: None,
                language: None,
                root_admin: Some(false),
            })?;
            let token = auth.issue_access_token(&user)?;
            Ok(Json(auth.build_token_response(&token, &user)))
        }
    }
}

/// GET /auth/me  (returns the authenticated user resource)
pub async fn me(
    State(_state): State<AppState>,
    auth_user: crate::auth::AuthUser,
) -> AppResult<Json<UserResource>> {
    Ok(Json(UserResource::from(&*auth_user.0)))
}
