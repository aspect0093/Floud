use crate::config::Config;
use crate::db::repo::UserRepository;
use crate::error::{AppError, AppResult};
use crate::models::{TokenResponse, User};
use crate::state::AppState;
use axum::{
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    middleware::Next,
    response::Response,
};
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tracing::warn;

/// Claims embedded in the JWT access token (mirrors Sanctum token/scopes).
#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub sub: i64, // user id
    pub username: String,
    pub root_admin: bool,
    pub exp: i64,
    pub iat: i64,
}

pub struct AuthService {
    config: Arc<Config>,
}

impl AuthService {
    pub fn new(config: Arc<Config>) -> Self {
        Self { config }
    }

    pub fn issue_access_token(&self, user: &User) -> AppResult<String> {
        let now = chrono::Utc::now().timestamp();
        let exp = now + self.config.jwt_access_ttl_seconds;
        let claims = Claims {
            sub: user.id,
            username: user.username.clone(),
            root_admin: user.root_admin,
            exp,
            iat: now,
        };
        let token = encode(
            &Header::new(Algorithm::HS256),
            &claims,
            &EncodingKey::from_secret(self.config.jwt_secret.as_bytes()),
        )
        .map_err(|e| AppError::Jwt(e.to_string()))?;
        Ok(token)
    }

    pub fn build_token_response(&self, token: &str, user: &User) -> TokenResponse {
        TokenResponse {
            access_token: token.to_string(),
            token_type: "Bearer".into(),
            expires_in: self.config.jwt_access_ttl_seconds,
        }
    }

    /// Verify a JWT and return its claims.
    pub fn verify_token(&self, token: &str) -> AppResult<Claims> {
        let validation = Validation {
            algorithms: vec![Algorithm::HS256],
            ..Default::default()
        };
        let token_data = decode::<Claims>(
            token,
            &DecodingKey::from_secret(self.config.jwt_secret.as_bytes()),
            &validation,
        )
        .map_err(|e| AppError::Unauthorized(format!("invalid token: {e}")))?;
        Ok(token_data.claims)
    }

    /// Hash a plaintext password with bcrypt (mirrors Laravel `Hash::make`).
    pub fn hash_password(&self, password: &str) -> AppResult<String> {
        bcrypt::hash(password, self.config.bcrypt_cost)
            .map_err(|e| AppError::Internal(format!("bcrypt hash: {e}")))
    }

    /// Verify a plaintext password against a bcrypt hash.
    pub fn verify_password(&self, password: &str, hash: &str) -> AppResult<bool> {
        Ok(bcrypt::verify(password, hash)
            .map_err(|e| AppError::Internal(format!("bcrypt verify: {e}"))?))
    }
}

/// Extract the Bearer token from the Authorization header.
pub fn bearer_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|s| s.to_string())
}

/// Auth middleware: resolves the authenticated user from a JWT and injects it into
/// request extensions. Mirrors the panel's `Authenticate` + Sanctum guard.
pub async fn auth_middleware(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Result<Response, AppError> {
    let token = bearer_token(request.headers())
        .ok_or_else(|| AppError::Unauthorized("missing bearer token".into()))?;
    let auth = AuthService::new(state.config.clone());
    let claims = auth.verify_token(&token)?;

    // Load the user (mirrors `request->user()`).
    let user = match state.db_driver {
        crate::state::DbDriver::Sql => {
            let repo: Box<dyn UserRepository> = match &state.sql_pool {
                Some(pool) => Box::new(crate::db::repo::user::SqlUserRepository::new(pool.clone())),
                None => return Err(AppError::Database("sql pool not configured".into())),
            };
            repo.find_by_id(&claims.sub.to_string())
                .await?
                .ok_or_else(|| AppError::Unauthorized("user not found".into()))?
        }
        crate::state::DbDriver::Mongo => {
            let repo = crate::db::repo::mongo_user::MongoUserRepository::new(
                state
                    .mongo
                    .clone()
                    .ok_or_else(|| AppError::MongoDb("mongo client not configured".into()))?,
                state.config.mongodb_database.clone(),
            );
            repo.find_by_id(&claims.sub.to_string())
                .await?
                .ok_or_else(|| AppError::Unauthorized("user not found".into()))?
        }
    };

    request.extensions_mut().insert(user);
    Ok(next.run(request).await)
}

/// Extractor that pulls the authenticated user from request extensions.
pub struct AuthUser(pub User);

impl From<User> for AuthUser {
    fn from(u: User) -> Self {
        Self(u)
    }
}

impl std::ops::Deref for AuthUser {
    type Target = User;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

pub async fn extract_auth_user(request: &Request) -> Option<User> {
    request.extensions().get::<User>().cloned()
}

#[derive(Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct RegisterRequest {
    pub username: String,
    pub email: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct PasswordResetRequest {
    pub email: String,
}
