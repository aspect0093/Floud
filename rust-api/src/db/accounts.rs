//! SQL storage for opaque user tokens and account API keys.

use crate::models::ApiKeyRow;
use chrono::{DateTime, Utc};
use sqlx::mysql::MySqlPool;
use sqlx::Row;

const API_KEY_COLUMNS: &str = "id, user_id, key_type, identifier, token, allowed_ips, memo, \
    last_used_at, created_at, expires_at, r_servers, r_nodes, r_allocations, r_users, \
    r_locations, r_nests, r_eggs, r_database_hosts, r_server_databases";

/// Create the `floud_tokens` table if it does not exist yet.
pub async fn ensure_tables(pool: &MySqlPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS floud_tokens (\
            id BIGINT UNSIGNED NOT NULL AUTO_INCREMENT,\
            user_id INT UNSIGNED NOT NULL,\
            token_hash CHAR(64) NOT NULL,\
            expires_at TIMESTAMP NULL,\
            created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,\
            PRIMARY KEY (id),\
            UNIQUE KEY floud_tokens_token_hash_unique (token_hash),\
            KEY floud_tokens_user_id_index (user_id)\
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci",
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn create_user_token(
    pool: &MySqlPool,
    user_id: u32,
    token_hash: &str,
    expires_at: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let now = Utc::now();
    sqlx::query(
        "INSERT INTO floud_tokens (user_id, token_hash, expires_at, created_at) VALUES (?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(token_hash)
    .bind(expires_at)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn find_user_id_by_token_hash(
    pool: &MySqlPool,
    token_hash: &str,
) -> Result<Option<u32>, sqlx::Error> {
    let now = Utc::now();
    let row = sqlx::query(
        "SELECT user_id FROM floud_tokens \
         WHERE token_hash = ? AND (expires_at IS NULL OR expires_at > ?) LIMIT 1",
    )
    .bind(token_hash)
    .bind(now)
    .fetch_optional(pool)
    .await?;
    match row {
        Some(row) => Ok(Some(row.try_get("user_id")?)),
        None => Ok(None),
    }
}

pub async fn delete_user_token(pool: &MySqlPool, token_hash: &str) -> Result<bool, sqlx::Error> {
    let result = sqlx::query("DELETE FROM floud_tokens WHERE token_hash = ?")
        .bind(token_hash)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn list_account_api_keys(
    pool: &MySqlPool,
    user_id: u32,
) -> Result<Vec<ApiKeyRow>, sqlx::Error> {
    let rows = sqlx::query(&format!(
        "SELECT {API_KEY_COLUMNS} FROM api_keys WHERE user_id = ? AND key_type = 1 ORDER BY id ASC"
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    rows.iter().map(ApiKeyRow::from_row).collect()
}

pub async fn count_account_api_keys(pool: &MySqlPool, user_id: u32) -> Result<u64, sqlx::Error> {
    let row = sqlx::query("SELECT COUNT(*) AS total FROM api_keys WHERE user_id = ? AND key_type = 1")
        .bind(user_id)
        .fetch_one(pool)
        .await?;
    let total: i64 = row.try_get("total")?;
    Ok(total.max(0) as u64)
}

pub async fn insert_account_api_key(
    pool: &MySqlPool,
    user_id: u32,
    identifier: &str,
    encrypted_token: &str,
    memo: &str,
    allowed_ips: Option<&str>,
) -> Result<ApiKeyRow, sqlx::Error> {
    let now = Utc::now();
    sqlx::query(
        "INSERT INTO api_keys (user_id, key_type, identifier, token, allowed_ips, memo, created_at, updated_at) \
         VALUES (?, 1, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(identifier)
    .bind(encrypted_token)
    .bind(allowed_ips)
    .bind(memo)
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;
    let row = sqlx::query(&format!(
        "SELECT {API_KEY_COLUMNS} FROM api_keys WHERE identifier = ? LIMIT 1"
    ))
    .bind(identifier)
    .fetch_one(pool)
    .await?;
    ApiKeyRow::from_row(&row)
}

pub async fn delete_account_api_key(
    pool: &MySqlPool,
    user_id: u32,
    identifier: &str,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "DELETE FROM api_keys WHERE user_id = ? AND key_type = 1 AND identifier = ?",
    )
    .bind(user_id)
    .bind(identifier)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}
