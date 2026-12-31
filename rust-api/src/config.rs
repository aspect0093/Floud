use serde::Deserialize;
use std::env;

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub app_env: String,
    pub app_url: String,
    pub app_key: String,
    pub host: String,
    pub port: u16,

    /// SQL database (PostgreSQL / MySQL / SQLite)
    pub database_url: String,

    /// MongoDB connection string
    pub mongodb_uri: String,
    pub mongodb_database: String,

    /// Redis connection string
    pub redis_uri: String,

    /// JWT signing secret (replaces Laravel Sanctum tokens)
    pub jwt_secret: String,
    pub jwt_access_ttl_seconds: i64,

    /// Bcrypt cost
    pub bcrypt_cost: u32,
}

impl Config {
    pub fn from_env() -> Result<Self, env::VarError> {
        Ok(Self {
            app_env: env::var("APP_ENV").unwrap_or_else(|_| "production".into()),
            app_url: env::var("APP_URL").unwrap_or_else(|_| "http://localhost".into()),
            app_key: env::var("APP_KEY").unwrap_or_else(|_| "base64:".into()),
            host: env::var("HOST").unwrap_or_else(|_| "0.0.0.0".into()),
            port: env::var("PORT")
                .unwrap_or_else(|_| "8000".into())
                .parse()
                .unwrap_or(8000),
            database_url: env::var("DATABASE_URL").unwrap_or_else(|_| {
                "postgres://pterodactyl:password@127.0.0.1:3306/pterodactyl".into()
            }),
            mongodb_uri: env::var("MONGODB_URI").unwrap_or_else(|_| {
                "mongodb://127.0.0.1:27017".into()
            }),
            mongodb_database: env::var("MONGODB_DATABASE").unwrap_or_else(|_| "pterodactyl".into()),
            redis_uri: env::var("REDIS_URI").unwrap_or_else(|_| "redis://127.0.0.1:6379".into()),
            jwt_secret: env::var("JWT_SECRET").unwrap_or_else(|_| {
                "change-me-in-production-use-a-strong-secret".into()
            }),
            jwt_access_ttl_seconds: env::var("JWT_ACCESS_TTL_SECONDS")
                .unwrap_or_else(|_| "3600".into())
                .parse()
                .unwrap_or(3600),
            bcrypt_cost: env::var("BCRYPT_COST")
                .unwrap_or_else(|_| "10".into())
                .parse()
                .unwrap_or(10),
        })
    }
}
