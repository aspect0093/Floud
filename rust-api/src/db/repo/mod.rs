use crate::error::AppResult;
use crate::models::{ApiKey, NewApiKey, NewServer, NewUser, Server, User};

pub mod cache;
pub mod mongo_server;
pub mod mongo_user;
pub mod server;
pub mod user;

/// Core repository contract. Handlers program against these traits, so the same handler
/// code works whether the backend is SQL (sqlx) or MongoDB. Redis caching is orthogonal
/// and handled by `CacheRepository`.
pub trait UserRepository: Send + Sync {
    fn find_by_id(&self, id: &str) -> AppResult<Option<User>>;
    fn find_by_uuid(&self, uuid: &str) -> AppResult<Option<User>>;
    fn find_by_email(&self, email: &str) -> AppResult<Option<User>>;
    fn create(&self, input: &NewUser) -> AppResult<User>;
    fn update_password(&self, id: &str, hash: &str) -> AppResult<()>;
    fn set_totp(&self, id: &str, secret: Option<&str>, enabled: bool) -> AppResult<()>;
    fn increment_login(&self, id: &str) -> AppResult<()>;
}

pub trait ServerRepository: Send + Sync {
    fn find_by_id(&self, id: &str) -> AppResult<Option<Server>>;
    fn find_by_uuid(&self, uuid: &str) -> AppResult<Option<Server>>;
    fn find_by_owner(&self, owner_id: &str) -> AppResult<Vec<Server>>;
    fn create(&self, input: &NewServer) -> AppResult<Server>;
    fn update_status(&self, id: &str, status: &str) -> AppResult<()>;
    fn delete(&self, id: &str) -> AppResult<()>;
}

pub trait ApiKeyRepository: Send + Sync {
    fn find_by_token_hash(&self, hash: &str) -> AppResult<Option<ApiKey>>;
    fn find_by_user(&self, user_id: &str) -> AppResult<Vec<ApiKey>>;
    fn create(&self, input: &NewApiKey) -> AppResult<ApiKey>;
    fn delete(&self, id: &str) -> AppResult<()>;
}

/// Redis-backed cache. Mirrors the panel's use of Redis for sessions/cache/rate limiting.
pub trait CacheRepository: Send + Sync {
    async fn get_json<T: serde::de::DeserializeOwned>(&self, key: &str) -> AppResult<Option<T>>;
    async fn set_json<T: serde::Serialize>(
        &self,
        key: &str,
        value: &T,
        ttl_seconds: u64,
    ) -> AppResult<()>;
    async fn del(&self, key: &str) -> AppResult<()>;
    async fn incr(&self, key: &str) -> AppResult<u64>;
    async fn expire(&self, key: &str, ttl_seconds: u64) -> AppResult<()>;
}
