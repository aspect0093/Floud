use crate::cache::Cache;
use crate::config::Config;
use crate::db::Database;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub db: Database,
    pub config: Arc<Config>,
    pub cache: Cache,
}
