//! SQL reads for client server subusers and schedules.

use crate::models::{ActivityLogRow, BackupRow, ServerTransferRow, ScheduleRow, SshKeyRow, SubuserRow, TaskRow, UserRow};
use crate::cron_util;
use sqlx::mysql::MySqlPool;
use sqlx::Row;

pub async fn list_subusers(pool: &MySqlPool, server_id: u32) -> Result<Vec<SubuserRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT u.id, u.external_id, u.uuid, u.username, u.email, u.name_first, u.name_last, \
         u.password, u.language, u.root_admin, u.use_totp, u.avatar, u.created_at, u.updated_at, \
         CAST(su.permissions AS CHAR) AS subuser_permissions \
         FROM subusers su JOIN users u ON u.id = su.user_id WHERE su.server_id = ? ORDER BY su.id ASC",
    )
    .bind(server_id)
    .fetch_all(pool)
    .await?;
    let mut list = Vec::with_capacity(rows.len());
    for row in rows {
        let user = UserRow::from_row(&row)?;
        let raw: String = row.try_get("subuser_permissions")?;
        let permissions = serde_json::from_str::<Vec<String>>(&raw).unwrap_or_default();
        list.push(SubuserRow { user, permissions });
    }
    Ok(list)
}

const SCHEDULE_COLUMNS: &str = "id, server_id, name, cron_day_of_week, cron_month, cron_day_of_month, \
    cron_hour, cron_minute, is_active, is_processing, only_when_online, last_run_at, next_run_at, \
    created_at, updated_at";

pub async fn list_schedules(pool: &MySqlPool, server_id: u32) -> Result<Vec<ScheduleRow>, sqlx::Error> {
    let rows = sqlx::query(&format!(
        "SELECT {SCHEDULE_COLUMNS} FROM schedules WHERE server_id = ? ORDER BY id ASC"
    ))
    .bind(server_id)
    .fetch_all(pool)
    .await?;
    rows.iter().map(ScheduleRow::from_row).collect()
}

pub async fn get_schedule(
    pool: &MySqlPool,
    server_id: u32,
    schedule_id: u32,
) -> Result<Option<ScheduleRow>, sqlx::Error> {
    let row = sqlx::query(&format!(
        "SELECT {SCHEDULE_COLUMNS} FROM schedules WHERE id = ? AND server_id = ? LIMIT 1"
    ))
    .bind(schedule_id)
    .bind(server_id)
    .fetch_optional(pool)
    .await?;
    row.as_ref().map(ScheduleRow::from_row).transpose()
}

pub async fn list_tasks(pool: &MySqlPool, schedule_id: u32) -> Result<Vec<TaskRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, schedule_id, sequence_id, action, payload, time_offset, is_queued, \
         continue_on_failure, created_at, updated_at FROM tasks WHERE schedule_id = ? \
         ORDER BY sequence_id ASC, id ASC",
    )
    .bind(schedule_id)
    .fetch_all(pool)
    .await?;
    rows.iter().map(TaskRow::from_row).collect()
}

pub async fn create_schedule(
    pool: &MySqlPool,
    server_id: u32,
    name: &str,
    minute: &str,
    hour: &str,
    day_of_month: &str,
    month: &str,
    day_of_week: &str,
    is_active: bool,
    only_when_online: bool,
) -> Result<ScheduleRow, sqlx::Error> {
    let now = chrono::Utc::now();
    let next_run = cron_util::next_run(minute, hour, day_of_month, month, day_of_week).ok();
    let result = sqlx::query(
        "INSERT INTO schedules (server_id, name, cron_minute, cron_hour, cron_day_of_month, cron_month, \
         cron_day_of_week, is_active, is_processing, only_when_online, next_run_at, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?, ?)",
    )
    .bind(server_id)
    .bind(name)
    .bind(minute)
    .bind(hour)
    .bind(day_of_month)
    .bind(month)
    .bind(day_of_week)
    .bind(if is_active { 1i8 } else { 0i8 })
    .bind(if only_when_online { 1u8 } else { 0u8 })
    .bind(next_run)
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;
    let id = result.last_insert_id() as u32;
    get_schedule(pool, server_id, id)
        .await?
        .ok_or(sqlx::Error::RowNotFound)
}

pub async fn update_schedule(
    pool: &MySqlPool,
    schedule_id: u32,
    server_id: u32,
    name: &str,
    minute: &str,
    hour: &str,
    day_of_month: &str,
    month: &str,
    day_of_week: &str,
    is_active: bool,
    only_when_online: bool,
) -> Result<ScheduleRow, sqlx::Error> {
    let now = chrono::Utc::now();
    let next_run = cron_util::next_run(minute, hour, day_of_month, month, day_of_week).ok();
    sqlx::query(
        "UPDATE schedules SET name = ?, cron_minute = ?, cron_hour = ?, cron_day_of_month = ?, cron_month = ?, \
         cron_day_of_week = ?, is_active = ?, only_when_online = ?, next_run_at = ?, updated_at = ? \
         WHERE id = ? AND server_id = ?",
    )
    .bind(name)
    .bind(minute)
    .bind(hour)
    .bind(day_of_month)
    .bind(month)
    .bind(day_of_week)
    .bind(if is_active { 1i8 } else { 0i8 })
    .bind(if only_when_online { 1u8 } else { 0u8 })
    .bind(next_run)
    .bind(now)
    .bind(schedule_id)
    .bind(server_id)
    .execute(pool)
    .await?;
    get_schedule(pool, server_id, schedule_id)
        .await?
        .ok_or(sqlx::Error::RowNotFound)
}

pub async fn delete_schedule(pool: &MySqlPool, schedule_id: u32, server_id: u32) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM tasks WHERE schedule_id = ?").bind(schedule_id).execute(pool).await?;
    sqlx::query("DELETE FROM schedules WHERE id = ? AND server_id = ?")
        .bind(schedule_id)
        .bind(server_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn create_task(
    pool: &MySqlPool,
    schedule_id: u32,
    sequence_id: u32,
    action: &str,
    payload: &str,
    time_offset: u32,
    continue_on_failure: bool,
) -> Result<TaskRow, sqlx::Error> {
    let now = chrono::Utc::now();
    let result = sqlx::query(
        "INSERT INTO tasks (schedule_id, sequence_id, action, payload, time_offset, is_queued, \
         continue_on_failure, created_at, updated_at) VALUES (?, ?, ?, ?, ?, 0, ?, ?, ?)",
    )
    .bind(schedule_id)
    .bind(sequence_id)
    .bind(action)
    .bind(payload)
    .bind(time_offset)
    .bind(if continue_on_failure { 1u8 } else { 0u8 })
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;
    let id = result.last_insert_id() as u32;
    // fetch
    let row = sqlx::query(
        "SELECT id, schedule_id, sequence_id, action, payload, time_offset, is_queued, \
         continue_on_failure, created_at, updated_at FROM tasks WHERE id = ? LIMIT 1",
    )
    .bind(id)
    .fetch_one(pool)
    .await?;
    TaskRow::from_row(&row)
}

pub async fn update_task(
    pool: &MySqlPool,
    task_id: u32,
    schedule_id: u32,
    sequence_id: u32,
    action: &str,
    payload: &str,
    time_offset: u32,
    continue_on_failure: bool,
) -> Result<TaskRow, sqlx::Error> {
    let now = chrono::Utc::now();
    sqlx::query(
        "UPDATE tasks SET sequence_id = ?, action = ?, payload = ?, time_offset = ?, \
         continue_on_failure = ?, updated_at = ? WHERE id = ? AND schedule_id = ?",
    )
    .bind(sequence_id)
    .bind(action)
    .bind(payload)
    .bind(time_offset)
    .bind(if continue_on_failure { 1u8 } else { 0u8 })
    .bind(now)
    .bind(task_id)
    .bind(schedule_id)
    .execute(pool)
    .await?;
    let row = sqlx::query(
        "SELECT id, schedule_id, sequence_id, action, payload, time_offset, is_queued, \
         continue_on_failure, created_at, updated_at FROM tasks WHERE id = ? LIMIT 1",
    )
    .bind(task_id)
    .fetch_one(pool)
    .await?;
    TaskRow::from_row(&row)
}

pub async fn delete_task(pool: &MySqlPool, task_id: u32, schedule_id: u32) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM tasks WHERE id = ? AND schedule_id = ?")
        .bind(task_id)
        .bind(schedule_id)
        .execute(pool)
        .await?;
    Ok(())
}
pub async fn create_subuser(
    pool: &MySqlPool,
    server_id: u32,
    user_id: u32,
    permissions: &[String],
) -> Result<(), sqlx::Error> {
    let perms = serde_json::to_string(permissions).unwrap_or_else(|_| "[]".to_string());
    sqlx::query("INSERT INTO subusers (user_id, server_id, permissions, created_at, updated_at) VALUES (?, ?, ?, ?, ?)")
        .bind(user_id)
        .bind(server_id)
        .bind(&perms)
        .bind(chrono::Utc::now())
        .bind(chrono::Utc::now())
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn update_subuser(
    pool: &MySqlPool,
    server_id: u32,
    user_id: u32,
    permissions: &[String],
) -> Result<(), sqlx::Error> {
    let perms = serde_json::to_string(permissions).unwrap_or_else(|_| "[]".to_string());
    sqlx::query("UPDATE subusers SET permissions = ?, updated_at = ? WHERE server_id = ? AND user_id = ?")
        .bind(&perms)
        .bind(chrono::Utc::now())
        .bind(server_id)
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn delete_subuser(
    pool: &MySqlPool,
    server_id: u32,
    user_id: u32,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM subusers WHERE server_id = ? AND user_id = ?")
        .bind(server_id)
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn list_backups(pool: &MySqlPool, server_id: u32) -> Result<Vec<BackupRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, server_id, uuid, upload_id, name, ignored_files, disk, checksum, bytes, is_successful, is_locked, completed_at, created_at, updated_at, deleted_at FROM backups WHERE server_id = ? AND deleted_at IS NULL ORDER BY created_at DESC",
    )
    .bind(server_id)
    .fetch_all(pool)
    .await?;
    rows.iter().map(BackupRow::from_row).collect()
}

pub async fn get_backup(pool: &MySqlPool, server_id: u32, backup_id: i64) -> Result<Option<BackupRow>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT id, server_id, uuid, upload_id, name, ignored_files, disk, checksum, bytes, is_successful, is_locked, completed_at, created_at, updated_at, deleted_at FROM backups WHERE server_id = ? AND id = ? AND deleted_at IS NULL",
    )
    .bind(server_id)
    .bind(backup_id)
    .fetch_optional(pool)
    .await?;
    match row {
        Some(r) => Ok(Some(BackupRow::from_row(&r)?)),
        None => Ok(None),
    }
}

pub async fn create_backup(
    pool: &MySqlPool,
    server_id: u32,
    uuid: &str,
    name: &str,
    ignored_files: &str,
    disk: &str,
    is_locked: bool,
) -> Result<BackupRow, sqlx::Error> {
    sqlx::query(
        "INSERT INTO backups (server_id, uuid, name, ignored_files, disk, is_locked, is_successful, bytes, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, 0, 0, NOW(), NOW())",
    )
    .bind(server_id)
    .bind(uuid)
    .bind(name)
    .bind(ignored_files)
    .bind(disk)
    .bind(if is_locked { 1i8 } else { 0i8 })
    .execute(pool)
    .await?;
    let row = sqlx::query(
        "SELECT id, server_id, uuid, upload_id, name, ignored_files, disk, checksum, bytes, is_successful, is_locked, completed_at, created_at, updated_at, deleted_at FROM backups WHERE server_id = ? AND uuid = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(server_id)
    .bind(uuid)
    .fetch_one(pool)
    .await?;
    BackupRow::from_row(&row)
}

pub async fn toggle_backup_lock(pool: &MySqlPool, backup_id: i64) -> Result<BackupRow, sqlx::Error> {
    sqlx::query("UPDATE backups SET is_locked = CASE WHEN is_locked = 1 THEN 0 ELSE 1 END, updated_at = NOW() WHERE id = ?")
        .bind(backup_id)
        .execute(pool)
        .await?;
    let row = sqlx::query(
        "SELECT id, server_id, uuid, upload_id, name, ignored_files, disk, checksum, bytes, is_successful, is_locked, completed_at, created_at, updated_at, deleted_at FROM backups WHERE id = ?",
    )
    .bind(backup_id)
    .fetch_one(pool)
    .await?;
    BackupRow::from_row(&row)
}

pub async fn delete_backup(pool: &MySqlPool, backup_id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE backups SET deleted_at = NOW() WHERE id = ?")
        .bind(backup_id)
        .execute(pool)
        .await?;
    Ok(())
}


pub async fn update_user_totp(pool: &MySqlPool, user_id: u32, totp_secret: Option<&str>, use_totp: bool) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE users SET totp_secret = ?, use_totp = ?, totp_authenticated_at = NULL, updated_at = NOW() WHERE id = ?")
        .bind(totp_secret)
        .bind(if use_totp { 1i8 } else { 0i8 })
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn list_ssh_keys(pool: &MySqlPool, user_id: u32) -> Result<Vec<SshKeyRow>, sqlx::Error> {
    let rows = sqlx::query("SELECT id, user_id, name, fingerprint, public_key, created_at, updated_at FROM user_ssh_keys WHERE user_id = ? AND deleted_at IS NULL ORDER BY created_at DESC")
        .bind(user_id)
        .fetch_all(pool)
        .await?;
    rows.iter().map(SshKeyRow::from_row).collect()
}

pub async fn create_ssh_key(pool: &MySqlPool, user_id: u32, name: &str, public_key: &str, fingerprint: &str) -> Result<SshKeyRow, sqlx::Error> {
    sqlx::query("INSERT INTO user_ssh_keys (user_id, name, fingerprint, public_key, created_at, updated_at) VALUES (?, ?, ?, ?, NOW(), NOW())")
        .bind(user_id)
        .bind(name)
        .bind(fingerprint)
        .bind(public_key)
        .execute(pool)
        .await?;
    let row = sqlx::query("SELECT id, user_id, name, fingerprint, public_key, created_at, updated_at FROM user_ssh_keys WHERE user_id = ? ORDER BY id DESC LIMIT 1")
        .bind(user_id)
        .fetch_one(pool)
        .await?;
    SshKeyRow::from_row(&row)
}

pub async fn delete_ssh_key(pool: &MySqlPool, user_id: u32, key_id: u32) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE user_ssh_keys SET deleted_at = NOW() WHERE user_id = ? AND id = ?")
        .bind(user_id)
        .bind(key_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn list_activity(pool: &MySqlPool, user_id: u32, page: u32, per_page: u32) -> Result<Vec<ActivityLogRow>, sqlx::Error> {
    let offset = (page.saturating_sub(1)) * per_page;
    let rows = sqlx::query(
        "SELECT al.id, al.batch, al.event, al.ip, al.description, al.properties, al.timestamp, al.api_key_id, als.actor_id FROM activity_logs al JOIN activity_log_subjects als ON als.activity_log_id = al.id WHERE als.subject_type LIKE '%User' AND als.subject_id = ? ORDER BY al.timestamp DESC LIMIT ? OFFSET ?",
    )
    .bind(user_id)
    .bind(per_page)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::new();
    for row in rows {
        out.push(ActivityLogRow {
            id: row.try_get("id")?,
            batch: row.try_get("batch").ok(),
            event: row.try_get("event")?,
            ip: row.try_get("ip")?,
            description: row.try_get("description").ok(),
            properties: row.try_get::<String, _>("properties").unwrap_or_else(|_| "{}".to_string()),
            timestamp: row.try_get::<chrono::NaiveDateTime, _>("timestamp").map(|d| d.to_string()).or_else(|_| row.try_get::<String,_>("timestamp")).unwrap_or_default(),
            api_key_id: row.try_get("api_key_id").ok(),
            actor_id: row.try_get("actor_id").ok(),
        });
    }
    Ok(out)
}


pub async fn replace_recovery_tokens(pool: &MySqlPool, user_id: u32, tokens: &[String]) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM recovery_tokens WHERE user_id = ?")
        .bind(user_id)
        .execute(pool)
        .await?;
    for token in tokens {
        sqlx::query("INSERT INTO recovery_tokens (user_id, token, created_at) VALUES (?, ?, NOW())")
            .bind(user_id)
            .bind(token)
            .execute(pool)
            .await?;
    }
    Ok(())
}

pub async fn delete_recovery_tokens(pool: &MySqlPool, user_id: u32) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM recovery_tokens WHERE user_id = ?")
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

// ---- Remote daemon helpers ----

pub async fn get_backup_by_uuid(pool: &MySqlPool, uuid: &str) -> Result<Option<BackupRow>, sqlx::Error> {
    let row = sqlx::query("SELECT * FROM backups WHERE uuid = ? LIMIT 1")
        .bind(uuid)
        .fetch_optional(pool)
        .await?;
    row.as_ref().map(BackupRow::from_row).transpose()
}

pub async fn update_backup_status(
    pool: &MySqlPool,
    backup_id: i64,
    is_successful: bool,
    checksum: Option<String>,
    bytes: i64,
    completed_at: chrono::DateTime<chrono::Utc>,
    is_locked: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE backups SET is_successful = ?, checksum = ?, bytes = ?, completed_at = ?, is_locked = ?, updated_at = ? WHERE id = ?",
    )
    .bind(if is_successful { 1i8 } else { 0i8 })
    .bind(checksum)
    .bind(bytes)
    .bind(completed_at.naive_utc())
    .bind(if is_locked { 1i8 } else { 0i8 })
    .bind(chrono::Utc::now().naive_utc())
    .bind(backup_id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get_active_transfer(pool: &MySqlPool, server_id: u32) -> Result<Option<ServerTransferRow>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT * FROM server_transfers WHERE server_id = ? AND successful IS NULL ORDER BY id DESC LIMIT 1",
    )
    .bind(server_id)
    .fetch_optional(pool)
    .await?;
    row.as_ref().map(ServerTransferRow::from_row).transpose()
}

pub async fn save_transfer(pool: &MySqlPool, transfer: &ServerTransferRow) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE server_transfers SET successful = ?, updated_at = ? WHERE id = ?",
    )
    .bind(transfer.successful.map(|v| if v { 1i8 } else { 0i8 }))
    .bind(chrono::Utc::now().naive_utc())
    .bind(transfer.id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn unassign_allocations(pool: &MySqlPool, ids: &[u32]) -> Result<(), sqlx::Error> {
    if ids.is_empty() {
        return Ok(());
    }
    let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!("UPDATE allocations SET server_id = NULL WHERE id IN ({})", placeholders);
    let mut q = sqlx::query(&sql);
    for id in ids {
        q = q.bind(*id);
    }
    q.execute(pool).await?;
    Ok(())
}

pub async fn create_activity_log(
    pool: &MySqlPool,
    event: &str,
    ip: &str,
    properties: &str,
    timestamp: chrono::DateTime<chrono::Utc>,
    actor_id: Option<u32>,
    actor_type: Option<&str>,
) -> Result<i64, sqlx::Error> {
    let result = sqlx::query(
        "INSERT INTO activity_logs (batch, event, ip, description, actor_type, actor_id, api_key_id, properties, timestamp) VALUES (NULL, ?, ?, NULL, ?, ?, NULL, ?, ?)",
    )
    .bind(event)
    .bind(ip)
    .bind(actor_type)
    .bind(actor_id)
    .bind(properties)
    .bind(timestamp.naive_utc())
    .execute(pool)
    .await?;
    Ok(result.last_insert_id() as i64)
}

pub async fn create_activity_subject(
    pool: &MySqlPool,
    activity_log_id: i64,
    subject_type: &str,
    subject_id: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO activity_log_subjects (activity_log_id, subject_type, subject_id) VALUES (?, ?, ?)")
        .bind(activity_log_id)
        .bind(subject_type)
        .bind(subject_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn list_backups_for_servers(pool: &MySqlPool, server_ids: &[u32]) -> Result<Vec<BackupRow>, sqlx::Error> {
    if server_ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = server_ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!("SELECT * FROM backups WHERE server_id IN ({})", placeholders);
    let mut q = sqlx::query(&sql);
    for id in server_ids {
        q = q.bind(*id);
    }
    let rows = q.fetch_all(pool).await?;
    rows.iter().map(BackupRow::from_row).collect()
}
