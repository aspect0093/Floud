use crate::config::Config;
use crate::error::AppError;
use redis::aio::ConnectionManager as RedisConn;

/// Create a Redis connection manager (used as the cache layer).
pub async fn connect(config: &Config) -> Result<RedisConn, AppError> {
    let client = redis::Client::open(config.redis_uri.as_str())
        .map_err(|e| AppError::Redis(format!("redis client open: {e}")))?;
    client
        .get_tokio_connection_manager()
        .await
        .map_err(|e| AppError::Redis(format!("redis connection manager: {e}")))
}
