pub mod mongo;
pub mod pool;
pub mod redis;
pub mod repo;

use crate::config::Config;
use crate::state::AppState;
use mongodb::Client as MongoClient;
use redis::aio::ConnectionManager as RedisConn;
use sqlx::Pool;
use std::sync::Arc;

/// Establish all configured database connections and return an `AppState`.
pub async fn connect(config: Arc<Config>) -> Result<AppState, crate::error::AppError> {
    let mut state = AppState::new(config);

    // SQL pool (sqlx, driver-agnostic via `sqlx::Any`)
    if let Ok(pool) = pool::connect(&state.config).await {
        tracing::info!("sql connection pool established");
        state = state.with_sql(pool);
    } else {
        tracing::warn!("sql database unavailable; continuing without sql pool");
    }

    // MongoDB client
    if let Ok(client) = mongo::connect(&state.config).await {
        tracing::info!("mongodb client established");
        state = state.with_mongo(client);
    } else {
        tracing::warn!("mongodb unavailable; continuing without mongodb client");
    }

    // Redis client
    if let Ok(conn) = redis::connect(&state.config).await {
        tracing::info!("redis connection established");
        state = state.with_redis(conn);
    } else {
        tracing::warn!("redis unavailable; continuing without redis cache");
    }

    Ok(state)
}

/// Convenience accessors so handlers don't repeat Option unwrapping.
pub trait DbExt {
    fn sql(&self) -> Result<&Pool<sqlx::Any>, crate::error::AppError>;
    fn mongo(&self) -> Result<&MongoClient, crate::error::AppError>;
    fn redis(&self) -> Result<&RedisConn, crate::error::AppError>;
}

impl DbExt for AppState {
    fn sql(&self) -> Result<&Pool<sqlx::Any>, crate::error::AppError> {
        self.sql_pool
            .as_ref()
            .ok_or_else(|| crate::error::AppError::Database("sql pool not configured".into()))
    }

    fn mongo(&self) -> Result<&MongoClient, crate::error::AppError> {
        self.mongo
            .as_ref()
            .ok_or_else(|| crate::error::AppError::MongoDb("mongo client not configured".into()))
    }

    fn redis(&self) -> Result<&RedisConn, crate::error::AppError> {
        self.redis
            .as_ref()
            .ok_or_else(|| crate::error::AppError::Redis("redis client not configured".into()))
    }
}
