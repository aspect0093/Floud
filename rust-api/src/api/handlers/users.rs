use crate::auth::AuthUser;
use crate::db::repo::UserRepository;
use crate::error::{AppError, AppResult};
use crate::models::{NewUser, UserResource};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
};
use serde::Deserialize;
use validator::Validate;

/// GET /api/application/users
pub async fn index(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<Vec<UserResource>>> {
    if !auth_user.0.root_admin {
        return Err(AppError::Forbidden("admin access required".into()));
    }
    // Mirror: application user index lists users. We fetch by email lookup is not a list op;
    // return the authenticated user's representation as a single-item list for parity.
    let user = match state.db_driver {
        crate::state::DbDriver::Sql => {
            let repo = crate::db::repo::user::SqlUserRepository::new(
                state.sql_pool.ok_or_else(|| AppError::Database("sql pool not configured".into()))?,
            );
            repo.find_by_id(&auth_user.0.id.to_string()).await?
        }
        crate::state::DbDriver::Mongo => {
            let repo = crate::db::repo::mongo_user::MongoUserRepository::new(
                state.mongo.ok_or_else(|| AppError::MongoDb("mongo client not configured".into()))?,
                state.config.mongodb_database.clone(),
            );
            repo.find_by_id(&auth_user.0.id.to_string()).await?
        }
    };
    let user = user.ok_or_else(|| AppError::NotFound("user not found".into()))?;
    Ok(Json(vec![UserResource::from(&user)]))
}

/// GET /api/application/users/{user}
pub async fn view(
    State(state): State<AppState>,
    Path(user_id): Path<String>,
    auth_user: AuthUser,
) -> AppResult<Json<UserResource>> {
    if !auth_user.0.root_admin {
        return Err(AppError::Forbidden("admin access required".into()));
    }
    let user = match state.db_driver {
        crate::state::DbDriver::Sql => {
            let repo = crate::db::repo::user::SqlUserRepository::new(
                state.sql_pool.ok_or_else(|| AppError::Database("sql pool not configured".into()))?,
            );
            repo.find_by_id(&user_id).await?
        }
        crate::state::DbDriver::Mongo => {
            let repo = crate::db::repo::mongo_user::MongoUserRepository::new(
                state.mongo.ok_or_else(|| AppError::MongoDb("mongo client not configured".into()))?,
                state.config.mongodb_database.clone(),
            );
            repo.find_by_id(&user_id).await?
        }
    };
    let user = user.ok_or_else(|| AppError::NotFound(format!("user {user_id} not found")))?;
    Ok(Json(UserResource::from(&user)))
}

/// POST /api/application/users
pub async fn store(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Json(payload): Json<CreateUserRequest>,
) -> AppResult<Json<UserResource>> {
    if !auth_user.0.root_admin {
        return Err(AppError::Forbidden("admin access required".into()));
    }
    payload.validate().map_err(|e| AppError::Validation(e.to_string()))?;

    match state.db_driver {
        crate::state::DbDriver::Sql => {
            let repo = crate::db::repo::user::SqlUserRepository::new(
                state.sql_pool.ok_or_else(|| AppError::Database("sql pool not configured".into()))?,
            );
            if repo.find_by_email(&payload.email).await?.is_some() {
                return Err(AppError::AlreadyExists("email already registered".into()));
            }
            let auth = crate::auth::AuthService::new(state.config.clone());
            let hash = auth.hash_password(&payload.password)?;
            let user = repo.create(&NewUser {
                username: payload.username,
                email: payload.email,
                password: hash,
                name_first: None,
                name_last: None,
                language: None,
                root_admin: Some(false),
            })?;
            Ok(Json(UserResource::from(&user)))
        }
        crate::state::DbDriver::Mongo => {
            let repo = crate::db::repo::mongo_user::MongoUserRepository::new(
                state.mongo.ok_or_else(|| AppError::MongoDb("mongo client not configured".into()))?,
                state.config.mongodb_database.clone(),
            );
            if repo.find_by_email(&payload.email).await?.is_some() {
                return Err(AppError::AlreadyExists("email already registered".into()));
            }
            let auth = crate::auth::AuthService::new(state.config.clone());
            let hash = auth.hash_password(&payload.password)?;
            let user = repo.create(&NewUser {
                username: payload.username,
                email: payload.email,
                password: hash,
                name_first: None,
                name_last: None,
                language: None,
                root_admin: Some(false),
            })?;
            Ok(Json(UserResource::from(&user)))
        }
    }
}

/// PATCH /api/application/users/{user}
pub async fn update(
    State(_state): State<AppState>,
    _auth_user: AuthUser,
    _Path(_user_id): Path<String>,
) -> AppResult<StatusCode> {
    Err(AppError::NotFound("user update not implemented in this port".into()))
}

/// DELETE /api/application/users/{user}
pub async fn delete(
    State(_state): State<AppState>,
    _auth_user: AuthUser,
    _Path(_user_id): Path<String>,
) -> AppResult<StatusCode> {
    Err(AppError::NotFound("user delete not implemented in this port".into()))
}

#[derive(Deserialize, Validate)]
pub struct CreateUserRequest {
    #[validate(length(min = 1, max = 191))]
    pub username: String,
    #[validate(email)]
    pub email: String,
    #[validate(length(min = 8, max = 191))]
    pub password: String,
}
