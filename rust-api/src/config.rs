use crate::crypto::parse_app_key;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DbBackend {
    Sql,
    Mongo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheLayer {
    None,
    Ram,
    Redis,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub app_url: String,
    pub host: String,
    pub port: u16,
    pub db_backend: DbBackend,
    /// Main database URL. Required. MySQL: `mysql://user:pass@host:3306/db`.
    /// MongoDB: `mongodb://host:27017/db` (the database name is part of the URL).
    pub database_url: String,
    pub db_pool_size: u32,
    pub cache_layer: CacheLayer,
    pub cache_ttl_seconds: u64,
    /// Required only when `CACHE_LAYER=redis`.
    pub redis_url: Option<String>,
    pub app_key: [u8; 32],
    /// Lifetime of opaque `floud_` user tokens (`TOKEN_TTL_SECONDS`, default 30 days).
    pub auth_token_ttl_seconds: i64,
    pub bcrypt_rounds: u32,
    pub use_server_identifiers: bool,
}

fn env_or(name: &str, default: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| default.to_string())
}

fn env_parse<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

fn truthy(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "1" | "true" | "on" | "yes"
    )
}

fn non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        // ----- Main database (required) -----
        let driver_raw = non_empty("DATABASE_DRIVER").unwrap_or_else(|| "sql".to_string())
            .to_ascii_lowercase();
        let db_backend = match driver_raw.as_str() {
            "sql" | "mysql" | "mariadb" => DbBackend::Sql,
            "mongo" | "mongodb" => DbBackend::Mongo,
            other => {
                return Err(format!(
                    "DATABASE_DRIVER must be 'sql' or 'mongo' (got '{other}')"
                ))
            }
        };

        let database_url = non_empty("DATABASE_URL").ok_or_else(|| {
            "DATABASE_URL is required: the main database URL must be set \
             (mysql://user:pass@host:3306/db for sql, mongodb://host:27017/db for mongo)"
                .to_string()
        })?;
        match db_backend {
            DbBackend::Sql => {
                if !database_url.starts_with("mysql://") && !database_url.starts_with("mariadb://") {
                    return Err(
                        "DATABASE_DRIVER=sql requires a mysql:// DATABASE_URL".to_string()
                    );
                }
            }
            DbBackend::Mongo => {
                if !database_url.starts_with("mongodb://") && !database_url.starts_with("mongodb+srv://") {
                    return Err(
                        "DATABASE_DRIVER=mongo requires a mongodb:// or mongodb+srv:// DATABASE_URL"
                            .to_string(),
                    );
                }
                let after_scheme = database_url
                    .split_once("://")
                    .map(|(_, rest)| rest)
                    .unwrap_or("");
                let has_db = after_scheme
                    .split('?')
                    .next()
                    .and_then(|authority| authority.split_once('/'))
                    .map(|(_, db)| !db.trim_matches('/').is_empty())
                    .unwrap_or(false);
                if !has_db {
                    return Err(
                        "MongoDB DATABASE_URL must include the database name, e.g. mongodb://127.0.0.1:27017/panel"
                            .to_string(),
                    );
                }
            }
        }

        // ----- Cache layer -----
        let cache_raw = non_empty("CACHE_LAYER")
            .unwrap_or_else(|| "ram".to_string())
            .to_ascii_lowercase();
        let cache_layer = match cache_raw.as_str() {
            "none" | "off" | "disabled" => CacheLayer::None,
            "ram" | "memory" => CacheLayer::Ram,
            "redis" => CacheLayer::Redis,
            other => {
                return Err(format!(
                    "CACHE_LAYER must be 'none', 'ram' or 'redis' (got '{other}')"
                ))
            }
        };
        let redis_url = if cache_layer == CacheLayer::Redis {
            Some(non_empty("REDIS_URL").ok_or_else(|| {
                "REDIS_URL is required when CACHE_LAYER=redis".to_string()
            })?)
        } else {
            None
        };

        let app_key_raw = env_or("APP_KEY", "");
        let app_key = parse_app_key(&app_key_raw)
            .map_err(|error| format!("APP_KEY is missing or invalid: {error}"))?;

        Ok(Self {
            app_url: env_or("APP_URL", "http://localhost").trim_end_matches('/').to_string(),
            host: env_or("HOST", "0.0.0.0"),
            port: env_parse::<u16>("PORT", 8000),
            db_backend,
            database_url,
            db_pool_size: env_parse::<u32>("DB_POOL_SIZE", 16),
            cache_layer,
            cache_ttl_seconds: env_parse::<u64>("CACHE_TTL_SECONDS", 30),
            redis_url,
            app_key,
            auth_token_ttl_seconds: env_parse::<i64>("TOKEN_TTL_SECONDS", 30 * 24 * 60 * 60),
            bcrypt_rounds: env_parse::<u32>("BCRYPT_ROUNDS", 10),
            use_server_identifiers: truthy(&env_or("PTERODACTYL_USE_SERVER_IDENTIFIERS", "false")),
        })
    }
}
