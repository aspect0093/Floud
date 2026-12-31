use crate::db::repo::CacheRepository;
use crate::error::{AppError, AppResult};
use redis::aio::ConnectionManager;

/// Redis-backed cache. Mirrors the panel's Redis usage (sessions, cache, rate-limit windows).
pub struct RedisCache {
    conn: ConnectionManager,
}

impl RedisCache {
    pub fn new(conn: ConnectionManager) -> Self {
        Self { conn }
    }
}

#[async_trait::async_trait]
impl CacheRepository for RedisCache {
    async fn get_json<T: serde::de::DeserializeOwned>(&self, key: &str) -> AppResult<Option<T>> {
        let mut conn = self.conn.clone();
        let val: Option<String> = redis::cmd("GET")
            .arg(key)
            .query_async(&mut conn)
            .await
            .map_err(|e| AppError::Redis(e.to_string()))?;
        match val {
            Some(s) => serde_json::from_str(&s)
                .map(Some)
                .map_err(|e| AppError::Redis(e.to_string())),
            None => Ok(None),
        }
    }

    async fn set_json<T: serde::Serialize>(
        &self,
        key: &str,
        value: &T,
        ttl_seconds: u64,
    ) -> AppResult<()> {
        let mut conn = self.conn.clone();
        let payload = serde_json::to_string(value).map_err(|e| AppError::Redis(e.to_string()))?;
        let _: () = redis::cmd("SETEX")
            .arg(key)
            .arg(ttl_seconds)
            .arg(payload)
            .query_async(&mut conn)
            .await
            .map_err(|e| AppError::Redis(e.to_string()))?;
        Ok(())
    }

    async fn del(&self, key: &str) -> AppResult<()> {
        let mut conn = self.conn.clone();
        let _: () = redis::cmd("DEL")
            .arg(key)
            .query_async(&mut conn)
            .await
            .map_err(|e| AppError::Redis(e.to_string()))?;
        Ok(())
    }

    async fn incr(&self, key: &str) -> AppResult<u64> {
        let mut conn = self.conn.clone();
        let n: u64 = redis::cmd("INCR")
            .arg(key)
            .query_async(&mut conn)
            .await
            .map_err(|e| AppError::Redis(e.to_string()))?;
        Ok(n)
    }

    async fn expire(&self, key: &str, ttl_seconds: u64) -> AppResult<()> {
        let mut conn = self.conn.clone();
        let _: () = redis::cmd("EXPIRE")
            .arg(key)
            .arg(ttl_seconds)
            .query_async(&mut conn)
            .await
            .map_err(|e| AppError::Redis(e.to_string()))?;
        Ok(())
    }
}
