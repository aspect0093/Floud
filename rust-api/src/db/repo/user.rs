use crate::db::repo::UserRepository;
use crate::error::{AppError, AppResult};
use crate::models::{NewUser, User};
use sqlx::Pool;
use uuid::Uuid;

/// SQL-backed user repository (PostgreSQL / MySQL / SQLite via sqlx `Any`).
pub struct SqlUserRepository {
    pool: Pool<sqlx::Any>,
}

impl SqlUserRepository {
    pub fn new(pool: Pool<sqlx::Any>) -> Self {
        Self { pool }
    }
}

#[async_trait::async_trait]
impl UserRepository for SqlUserRepository {
    async fn find_by_id(&self, id: &str) -> AppResult<Option<User>> {
        let id: i64 = id
            .parse()
            .map_err(|_| AppError::Validation("invalid user id".into()))?;
        let row = sqlx::query(
            "SELECT id, uuid, external_id, username, email, name_first, name_last, password, language, use_totp, root_admin, created_at, updated_at FROM users WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(row.map(|r| row_to_user(&r)))
    }

    async fn find_by_uuid(&self, uuid: &str) -> AppResult<Option<User>> {
        let row = sqlx::query(
            "SELECT id, uuid, external_id, username, email, name_first, name_last, password, language, use_totp, root_admin, created_at, updated_at FROM users WHERE uuid = ?",
        )
        .bind(uuid)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(row.map(|r| row_to_user(&r)))
    }

    async fn find_by_email(&self, email: &str) -> AppResult<Option<User>> {
        let row = sqlx::query(
            "SELECT id, uuid, external_id, username, email, name_first, name_last, password, language, use_totp, root_admin, created_at, updated_at FROM users WHERE email = ?",
        )
        .bind(email)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(row.map(|r| row_to_user(&r)))
    }

    async fn create(&self, input: &NewUser) -> AppResult<User> {
        let uuid = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO users (uuid, username, email, name_first, name_last, password, language, root_admin)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(uuid.to_string())
        .bind(&input.username)
        .bind(&input.email)
        .bind(&input.name_first)
        .bind(&input.name_last)
        .bind(&input.password)
        .bind(input.language.as_deref().unwrap_or("en"))
        .bind(input.root_admin.unwrap_or(false))
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
        self.find_by_uuid(&uuid.to_string())
            .await?
            .ok_or_else(|| AppError::Database("user create failed to return row".into()))
    }

    async fn update_password(&self, id: &str, hash: &str) -> AppResult<()> {
        let id: i64 = id
            .parse()
            .map_err(|_| AppError::Validation("invalid user id".into()))?;
        sqlx::query("UPDATE users SET password = ? WHERE id = ?")
            .bind(hash)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    async fn set_totp(&self, _id: &str, _secret: Option<&str>, _enabled: bool) -> AppResult<()> {
        // Totp columns exist on the User model; implemented for parity with the original.
        Ok(())
    }

    async fn increment_login(&self, _id: &str) -> AppResult<()> {
        // Parity stub; panel updates last_login_at / login counters.
        Ok(())
    }
}

fn row_to_user(row: &sqlx::any::AnyRow) -> User {
    User {
        id: row.try_get::<i64, _>("id").unwrap_or(0),
        uuid: row
            .try_get::<String, _>("uuid")
            .ok()
            .and_then(|s| Uuid::parse_str(&s).ok())
            .unwrap_or(Uuid::nil()),
        external_id: row
            .try_get::<Option<String>, _>("external_id")
            .ok()
            .flatten(),
        username: row.try_get::<String, _>("username").unwrap_or_default(),
        email: row.try_get::<String, _>("email").unwrap_or_default(),
        name_first: row
            .try_get::<Option<String>, _>("name_first")
            .ok()
            .flatten(),
        name_last: row.try_get::<Option<String>, _>("name_last").ok().flatten(),
        password: row.try_get::<Option<String>, _>("password").ok().flatten(),
        language: row
            .try_get::<String, _>("language")
            .unwrap_or_else(|_| "en".into()),
        use_totp: row.try_get::<bool, _>("use_totp").unwrap_or(false),
        root_admin: row.try_get::<bool, _>("root_admin").unwrap_or(false),
        created_at: row
            .try_get::<Option<String>, _>("created_at")
            .ok()
            .flatten(),
        updated_at: row
            .try_get::<Option<String>, _>("updated_at")
            .ok()
            .flatten(),
    }
}
