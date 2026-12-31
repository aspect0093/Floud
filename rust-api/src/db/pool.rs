use crate::config::Config;
use crate::error::AppError;
use sqlx::Pool;

/// Create the sqlx connection pool. Uses `sqlx::Any` so the same pool works with
/// PostgreSQL, MySQL/MariaDB, or SQLite based on the DATABASE_URL scheme.
pub async fn connect(config: &Config) -> Result<Pool<sqlx::Any>, AppError> {
    Pool::<sqlx::Any>::connect(&config.database_url)
        .await
        .map_err(|e| AppError::Database(format!("sqlx pool connect: {e}")))
}
