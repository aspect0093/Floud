use crate::models::UserRow;
use chrono::Utc;
use sqlx::mysql::MySqlPool;
use sqlx::{MySql, QueryBuilder, Row};
use uuid::Uuid;

const USER_COLUMNS: &str = "id, external_id, uuid, username, email, name_first, name_last, password, \
    language, root_admin, use_totp, avatar, created_at, updated_at";

pub async fn get_user_by_id(pool: &MySqlPool, id: u32) -> Result<Option<UserRow>, sqlx::Error> {
    let row = sqlx::query(&format!(
        "SELECT {USER_COLUMNS} FROM users WHERE id = ? LIMIT 1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?;
    row.as_ref().map(UserRow::from_row).transpose()
}

pub async fn get_user_by_email(pool: &MySqlPool, email: &str) -> Result<Option<UserRow>, sqlx::Error> {
    let row = sqlx::query(&format!(
        "SELECT {USER_COLUMNS} FROM users WHERE email = ? LIMIT 1"
    ))
    .bind(email)
    .fetch_optional(pool)
    .await?;
    row.as_ref().map(UserRow::from_row).transpose()
}

/// Login accepts an email address or a username (case-insensitive username).
pub async fn get_user_by_login(pool: &MySqlPool, login: &str) -> Result<Option<UserRow>, sqlx::Error> {
    let row = sqlx::query(&format!(
        "SELECT {USER_COLUMNS} FROM users WHERE email = ? OR username = ? LIMIT 1"
    ))
    .bind(login)
    .bind(login.to_ascii_lowercase())
    .fetch_optional(pool)
    .await?;
    row.as_ref().map(UserRow::from_row).transpose()
}

pub struct NewUser {
    pub external_id: Option<String>,
    pub username: String,
    pub email: String,
    pub name_first: Option<String>,
    pub name_last: Option<String>,
    pub password_hash: String,
    pub language: String,
    pub root_admin: bool,
}

pub async fn create_user(pool: &MySqlPool, input: &NewUser) -> Result<UserRow, sqlx::Error> {
    let uuid = Uuid::new_v4().to_string();
    let now = Utc::now();
    sqlx::query(
        "INSERT INTO users (external_id, uuid, username, email, name_first, name_last, password, language, \
         root_admin, use_totp, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?)",
    )
    .bind(&input.external_id)
    .bind(&uuid)
    .bind(&input.username)
    .bind(&input.email)
    .bind(&input.name_first)
    .bind(&input.name_last)
    .bind(&input.password_hash)
    .bind(&input.language)
    .bind(u8::from(input.root_admin))
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;

    let row = sqlx::query(&format!(
        "SELECT {USER_COLUMNS} FROM users WHERE uuid = ? LIMIT 1"
    ))
    .bind(&uuid)
    .fetch_one(pool)
    .await?;
    UserRow::from_row(&row)
}

/// Persist a full user record (caller merges partial PATCH fields first).
pub async fn save_user(pool: &MySqlPool, user: &UserRow) -> Result<UserRow, sqlx::Error> {
    let now = Utc::now();
    sqlx::query(
        "UPDATE users SET external_id = ?, username = ?, email = ?, name_first = ?, name_last = ?, \
         password = ?, language = ?, root_admin = ?, updated_at = ? WHERE id = ?",
    )
    .bind(&user.external_id)
    .bind(&user.username)
    .bind(&user.email)
    .bind(&user.name_first)
    .bind(&user.name_last)
    .bind(&user.password)
    .bind(&user.language)
    .bind(u8::from(user.root_admin))
    .bind(now)
    .bind(user.id)
    .execute(pool)
    .await?;
    get_user_by_id(pool, user.id)
        .await?
        .ok_or(sqlx::Error::RowNotFound)
}

pub async fn delete_user(pool: &MySqlPool, id: u32) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

async fn count_unique(
    pool: &MySqlPool,
    column: &str,
    value: &str,
    ignore_id: Option<u32>,
) -> Result<bool, sqlx::Error> {
    let sql = match ignore_id {
        Some(_) => format!("SELECT COUNT(*) AS total FROM users WHERE {column} = ? AND id <> ?"),
        None => format!("SELECT COUNT(*) AS total FROM users WHERE {column} = ?"),
    };
    let mut query = sqlx::query(&sql).bind(value);
    if let Some(id) = ignore_id {
        query = query.bind(id);
    }
    let row = query.fetch_one(pool).await?;
    let total: i64 = row.try_get("total")?;
    Ok(total > 0)
}

pub async fn email_exists(
    pool: &MySqlPool,
    email: &str,
    ignore_id: Option<u32>,
) -> Result<bool, sqlx::Error> {
    count_unique(pool, "email", email, ignore_id).await
}

pub async fn username_exists(
    pool: &MySqlPool,
    username: &str,
    ignore_id: Option<u32>,
) -> Result<bool, sqlx::Error> {
    count_unique(pool, "username", username, ignore_id).await
}

pub async fn external_id_exists(
    pool: &MySqlPool,
    external_id: &str,
    ignore_id: Option<u32>,
) -> Result<bool, sqlx::Error> {
    count_unique(pool, "external_id", external_id, ignore_id).await
}

pub struct UserFilters {
    pub email: Option<String>,
    pub uuid: Option<String>,
    pub username: Option<String>,
    pub external_id: Option<String>,
    pub sort: String,
    pub page: u32,
    pub per_page: u32,
}

pub async fn list_users(
    pool: &MySqlPool,
    filters: &UserFilters,
) -> Result<(Vec<UserRow>, u64), sqlx::Error> {
    let mut count: QueryBuilder<MySql> = QueryBuilder::new("SELECT COUNT(*) AS total FROM users WHERE 1=1");
    let mut list: QueryBuilder<MySql> = QueryBuilder::new(format!(
        "SELECT {USER_COLUMNS} FROM users WHERE 1=1"
    ));

    for (column, value) in [
        ("email", &filters.email),
        ("uuid", &filters.uuid),
        ("username", &filters.username),
        ("external_id", &filters.external_id),
    ] {
        if let Some(value) = value {
            count.push(format!(" AND {column} = ")).push_bind(value.clone());
            list.push(format!(" AND {column} = ")).push_bind(value.clone());
        }
    }

    let order = match filters.sort.as_str() {
        "-id" => "id DESC",
        "uuid" => "uuid ASC",
        "-uuid" => "uuid DESC",
        _ => "id ASC",
    };
    count.push(" ORDER BY id ASC");
    list.push(" ORDER BY ").push(order);

    let offset = u64::from(filters.page.saturating_sub(1)) * u64::from(filters.per_page);
    list.push(" LIMIT ").push_bind(filters.per_page).push(" OFFSET ").push_bind(offset);

    let total: i64 = count.build().fetch_one(pool).await?.try_get("total")?;
    let rows = list.build().fetch_all(pool).await?;
    let users = rows
        .iter()
        .map(UserRow::from_row)
        .collect::<Result<Vec<_>, _>>()?;
    Ok((users, total.max(0) as u64))
}
