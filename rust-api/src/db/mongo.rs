use crate::config::Config;
use crate::error::AppError;
use mongodb::Client as MongoClient;

/// Create a MongoDB client.
pub async fn connect(config: &Config) -> Result<MongoClient, AppError> {
    MongoClient::with_uri_str(&config.mongodb_uri)
        .await
        .map_err(|e| AppError::MongoDb(format!("mongodb connect: {e}")))
}

/// Obtain a handle to the configured database.
pub fn database(client: &MongoClient, config: &Config) -> mongodb::Database {
    client.database(&config.mongodb_database)
}
