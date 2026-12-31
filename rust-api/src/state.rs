use crate::config::Config;
use mongodb::Client as MongoClient;
use redis::aio::ConnectionManager as RedisConnectionManager;
use sqlx::Pool;
use std::sync::Arc;

/// Database driver selection. The panel originally runs on SQL (MySQL/MariaDB/PostgreSQL
/// via Laravel). The Rust port supports SQL, MongoDB, and Redis behind repository traits
/// so any driver can be swapped without touching handler logic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DbDriver {
    #[default]
    Sql,
    Mongo,
}

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub db_driver: DbDriver,
    /// SQL connection pool (Postgres / MySQL / SQLite via sqlx)
    pub sql_pool: Option<sqlx::Pool<sqlx::Any>>,
    /// MongoDB client
    pub mongo: Option<MongoClient>,
    /// Redis connection manager (cache)
    pub redis: Option<RedisConnectionManager>,
}

impl AppState {
    pub fn new(config: Arc<Config>) -> Self {
        Self {
            config,
            db_driver: DbDriver::default(),
            sql_pool: None,
            mongo: None,
            redis: None,
        }
    }

    pub fn with_sql(mut self, pool: Pool<sqlx::Any>) -> Self {
        self.db_driver = DbDriver::Sql;
        self.sql_pool = Some(pool);
        self
    }

    pub fn with_mongo(mut self, client: MongoClient) -> Self {
        self.db_driver = DbDriver::Mongo;
        self.mongo = Some(client);
        self
    }

    pub fn with_redis(mut self, redis: RedisConnectionManager) -> Self {
        self.redis = Some(redis);
        self
    }
}
