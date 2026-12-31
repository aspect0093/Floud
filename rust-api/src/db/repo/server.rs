use crate::db::repo::ServerRepository;
use crate::error::{AppError, AppResult};
use crate::models::{NewServer, Server};
use sqlx::Pool;
use uuid::Uuid;

/// SQL-backed server repository (mirrors the `servers` Eloquent model/table).
pub struct SqlServerRepository {
    pool: Pool<sqlx::Any>,
}

impl SqlServerRepository {
    pub fn new(pool: Pool<sqlx::Any>) -> Self {
        Self { pool }
    }
}

#[async_trait::async_trait]
impl ServerRepository for SqlServerRepository {
    async fn find_by_id(&self, id: &str) -> AppResult<Option<Server>> {
        let id: i64 = id
            .parse()
            .map_err(|_| AppError::Validation("invalid server id".into()))?;
        let row = sqlx::query(
            "SELECT id, uuid, uuid_short, external_id, owner_id, node_id, allocation_id, egg_id, name, description, status, memory, swap, disk, io, cpu, threads, oom_disabled, skip_scripts, startup, image, database_limit, allocation_limit, backup_limit, is_suspended, created_at, updated_at FROM servers WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(row.map(|r| row_to_server(&r)))
    }

    async fn find_by_uuid(&self, uuid: &str) -> AppResult<Option<Server>> {
        let row = sqlx::query(
            "SELECT id, uuid, uuid_short, external_id, owner_id, node_id, allocation_id, egg_id, name, description, status, memory, swap, disk, io, cpu, threads, oom_disabled, skip_scripts, startup, image, database_limit, allocation_limit, backup_limit, is_suspended, created_at, updated_at FROM servers WHERE uuid = ?",
        )
        .bind(uuid)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(row.map(|r| row_to_server(&r)))
    }

    async fn find_by_owner(&self, owner_id: &str) -> AppResult<Vec<Server>> {
        let owner_id: i64 = owner_id
            .parse()
            .map_err(|_| AppError::Validation("invalid owner id".into()))?;
        let rows = sqlx::query(
            "SELECT id, uuid, uuid_short, external_id, owner_id, node_id, allocation_id, egg_id, name, description, status, memory, swap, disk, io, cpu, threads, oom_disabled, skip_scripts, startup, image, database_limit, allocation_limit, backup_limit, is_suspended, created_at, updated_at FROM servers WHERE owner_id = ? ORDER BY id DESC",
        )
        .bind(owner_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(rows.iter().map(|r| row_to_server(r)).collect())
    }

    async fn create(&self, input: &NewServer) -> AppResult<Server> {
        let uuid = Uuid::new_v4();
        let uuid_short = uuid.to_string()[..8].to_string();
        sqlx::query(
            "INSERT INTO servers (uuid, uuid_short, external_id, owner_id, node_id, allocation_id, egg_id, name, description, status, memory, swap, disk, io, cpu, threads, oom_disabled, skip_scripts, startup, image, database_limit, allocation_limit, backup_limit, is_suspended)
             VALUES (?, ?, NULL, ?, NULL, ?, ?, ?, ?, 'installing', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, FALSE)",
        )
        .bind(uuid.to_string())
        .bind(&uuid_short)
        .bind(input.owner_id)
        .bind(input.allocation_id)
        .bind(input.egg_id)
        .bind(&input.name)
        .bind(&input.description)
        .bind(input.memory)
        .bind(input.swap)
        .bind(input.disk)
        .bind(input.io)
        .bind(input.cpu)
        .bind(&input.threads)
        .bind(input.oom_disabled.unwrap_or(true))
        .bind(input.skip_scripts.unwrap_or(false))
        .bind(&input.startup)
        .bind(&input.image)
        .bind(input.database_limit.unwrap_or(0))
        .bind(input.allocation_limit.unwrap_or(0))
        .bind(input.backup_limit.unwrap_or(0))
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
        self.find_by_uuid(&uuid.to_string())
            .await?
            .ok_or_else(|| AppError::Database("server create failed to return row".into()))
    }

    async fn update_status(&self, id: &str, status: &str) -> AppResult<()> {
        let id: i64 = id
            .parse()
            .map_err(|_| AppError::Validation("invalid server id".into()))?;
        sqlx::query("UPDATE servers SET status = ? WHERE id = ?")
            .bind(status)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    async fn delete(&self, id: &str) -> AppResult<()> {
        let id: i64 = id
            .parse()
            .map_err(|_| AppError::Validation("invalid server id".into()))?;
        sqlx::query("DELETE FROM servers WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }
}

fn row_to_server(row: &sqlx::any::AnyRow) -> Server {
    Server {
        id: row.try_get::<i64, _>("id").unwrap_or(0),
        uuid: row
            .try_get::<String, _>("uuid")
            .ok()
            .and_then(|s| Uuid::parse_str(&s).ok())
            .unwrap_or(Uuid::nil()),
        uuid_short: row.try_get::<String, _>("uuid_short").unwrap_or_default(),
        external_id: row
            .try_get::<Option<String>, _>("external_id")
            .ok()
            .flatten(),
        owner_id: row.try_get::<i64, _>("owner_id").unwrap_or(0),
        node_id: row.try_get::<Option<i64>, _>("node_id").ok().flatten(),
        allocation_id: row
            .try_get::<Option<i64>, _>("allocation_id")
            .ok()
            .flatten(),
        egg_id: row.try_get::<Option<i64>, _>("egg_id").ok().flatten(),
        name: row.try_get::<String, _>("name").unwrap_or_default(),
        description: row
            .try_get::<Option<String>, _>("description")
            .ok()
            .flatten(),
        status: row.try_get::<String, _>("status").unwrap_or_default(),
        memory: row.try_get::<i64, _>("memory").unwrap_or(0),
        swap: row.try_get::<i64, _>("swap").unwrap_or(0),
        disk: row.try_get::<i64, _>("disk").unwrap_or(0),
        io: row.try_get::<i64, _>("io").unwrap_or(0),
        cpu: row.try_get::<i64, _>("cpu").unwrap_or(0),
        threads: row.try_get::<Option<String>, _>("threads").ok().flatten(),
        oom_disabled: row.try_get::<bool, _>("oom_disabled").unwrap_or(false),
        skip_scripts: row.try_get::<bool, _>("skip_scripts").unwrap_or(false),
        startup: row.try_get::<String, _>("startup").unwrap_or_default(),
        image: row.try_get::<String, _>("image").unwrap_or_default(),
        database_limit: row.try_get::<i64, _>("database_limit").unwrap_or(0),
        allocation_limit: row.try_get::<i64, _>("allocation_limit").unwrap_or(0),
        backup_limit: row.try_get::<i64, _>("backup_limit").unwrap_or(0),
        is_suspended: row.try_get::<bool, _>("is_suspended").unwrap_or(false),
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
