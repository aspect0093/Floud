use crate::models::{
    AllocationRow, EggVariableRow, ServerDatabaseRow, ServerRow, SERVER_COLUMNS, SERVER_FROM,
};
use sqlx::mysql::MySqlPool;
use sqlx::{MySql, QueryBuilder, Row};

pub struct ClientServerFilters {
    pub access_type: Option<String>,
    pub uuid: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub external_id: Option<String>,
    pub search: Option<String>,
    pub page: u32,
    pub per_page: u32,
}

fn push_client_scope(qb: &mut QueryBuilder<MySql>, user_id: u32, root_admin: bool, access_type: Option<&str>) {
    match access_type {
        Some("admin") => {
            if root_admin {
                qb.push(" AND s.id NOT IN (SELECT s2.id FROM servers s2 LEFT JOIN subusers su ON su.server_id = s2.id WHERE s2.owner_id = ")
                    .push_bind(user_id)
                    .push(" OR su.user_id = ")
                    .push_bind(user_id)
                    .push(")");
            } else {
                qb.push(" AND 1 = 2");
            }
        }
        Some("admin-all") => {
            if !root_admin {
                qb.push(" AND 1 = 2");
            }
        }
        Some("owner") => {
            qb.push(" AND s.owner_id = ").push_bind(user_id);
        }
        _ => {
            qb.push(" AND (s.owner_id = ").push_bind(user_id)
                .push(" OR s.id IN (SELECT server_id FROM subusers WHERE user_id = ")
                .push_bind(user_id)
                .push("))");
        }
    }
}

pub async fn list_client_servers(
    pool: &MySqlPool,
    user_id: u32,
    root_admin: bool,
    filters: &ClientServerFilters,
) -> Result<(Vec<ServerRow>, u64), sqlx::Error> {
    let mut count: QueryBuilder<MySql> = QueryBuilder::new(format!(
        "SELECT COUNT(DISTINCT s.id) AS total {SERVER_FROM} WHERE 1=1"
    ));
    let mut list: QueryBuilder<MySql> = QueryBuilder::new(format!(
        "SELECT {SERVER_COLUMNS} {SERVER_FROM} WHERE 1=1"
    ));

    push_client_scope(&mut count, user_id, root_admin, filters.access_type.as_deref());
    push_client_scope(&mut list, user_id, root_admin, filters.access_type.as_deref());

    for (column, value) in [
        ("s.uuid", &filters.uuid),
        ("s.name", &filters.name),
        ("s.description", &filters.description),
        ("s.external_id", &filters.external_id),
    ] {
        if let Some(value) = value {
            count.push(format!(" AND {column} = ")).push_bind(value.clone());
            list.push(format!(" AND {column} = ")).push_bind(value.clone());
        }
    }
    if let Some(search) = &filters.search {
        let like = format!("%{search}%");
        let clause = " AND (s.name LIKE ? OR s.uuid LIKE ? OR s.uuidShort LIKE ? OR s.external_id LIKE ?)";
        count.push(clause);
        list.push(clause);
        for _ in 0..4 {
            count.push_bind(like.clone());
            list.push_bind(like.clone());
        }
    }

    count.push(" ORDER BY 1");
    list.push(" ORDER BY s.id ASC");
    let offset = u64::from(filters.page.saturating_sub(1)) * u64::from(filters.per_page);
    list.push(" LIMIT ").push_bind(filters.per_page).push(" OFFSET ").push_bind(offset);

    let total: i64 = count.build().fetch_one(pool).await?.try_get("total")?;
    let rows = list.build().fetch_all(pool).await?;
    let servers = rows
        .iter()
        .map(ServerRow::from_row)
        .collect::<Result<Vec<_>, _>>()?;
    Ok((servers, total.max(0) as u64))
}

pub struct AppServerFilters {
    pub uuid: Option<String>,
    pub uuid_short: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub image: Option<String>,
    pub external_id: Option<String>,
    pub search: Option<String>,
    pub sort: String,
    pub page: u32,
    pub per_page: u32,
}

pub async fn list_app_servers(
    pool: &MySqlPool,
    filters: &AppServerFilters,
) -> Result<(Vec<ServerRow>, u64), sqlx::Error> {
    let mut count: QueryBuilder<MySql> = QueryBuilder::new(format!(
        "SELECT COUNT(*) AS total {SERVER_FROM} WHERE 1=1"
    ));
    let mut list: QueryBuilder<MySql> = QueryBuilder::new(format!(
        "SELECT {SERVER_COLUMNS} {SERVER_FROM} WHERE 1=1"
    ));

    for (column, value) in [
        ("s.uuid", &filters.uuid),
        ("s.uuidShort", &filters.uuid_short),
        ("s.name", &filters.name),
        ("s.description", &filters.description),
        ("s.image", &filters.image),
        ("s.external_id", &filters.external_id),
    ] {
        if let Some(value) = value {
            count.push(format!(" AND {column} = ")).push_bind(value.clone());
            list.push(format!(" AND {column} = ")).push_bind(value.clone());
        }
    }
    if let Some(search) = &filters.search {
        let like = format!("%{search}%");
        let clause = " AND (s.uuid LIKE ? OR s.uuidShort LIKE ? OR s.name LIKE ? OR s.description LIKE ? OR s.external_id LIKE ?)";
        count.push(clause);
        list.push(clause);
        for _ in 0..5 {
            count.push_bind(like.clone());
            list.push_bind(like.clone());
        }
    }

    let order = match filters.sort.as_str() {
        "-id" => "s.id DESC",
        "uuid" => "s.uuid ASC",
        "-uuid" => "s.uuid DESC",
        _ => "s.id ASC",
    };
    count.push(" ORDER BY 1");
    list.push(" ORDER BY ").push(order);
    let offset = u64::from(filters.page.saturating_sub(1)) * u64::from(filters.per_page);
    list.push(" LIMIT ").push_bind(filters.per_page).push(" OFFSET ").push_bind(offset);

    let total: i64 = count.build().fetch_one(pool).await?.try_get("total")?;
    let rows = list.build().fetch_all(pool).await?;
    let servers = rows
        .iter()
        .map(ServerRow::from_row)
        .collect::<Result<Vec<_>, _>>()?;
    Ok((servers, total.max(0) as u64))
}

pub async fn get_server_by_id(pool: &MySqlPool, id: u32) -> Result<Option<ServerRow>, sqlx::Error> {
    let row = sqlx::query(&format!(
        "SELECT {SERVER_COLUMNS} {SERVER_FROM} WHERE s.id = ? LIMIT 1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?;
    row.as_ref().map(ServerRow::from_row).transpose()
}

/// Route binding for the client API: accepts the full UUID or the short UUID.
pub async fn get_server_by_identifier(
    pool: &MySqlPool,
    identifier: &str,
) -> Result<Option<ServerRow>, sqlx::Error> {
    let row = sqlx::query(&format!(
        "SELECT {SERVER_COLUMNS} {SERVER_FROM} WHERE s.uuid = ? OR s.uuidShort = ? LIMIT 1"
    ))
    .bind(identifier)
    .bind(identifier)
    .fetch_optional(pool)
    .await?;
    row.as_ref().map(ServerRow::from_row).transpose()
}

pub async fn subuser_permissions(
    pool: &MySqlPool,
    server_id: u32,
    user_id: u32,
) -> Result<Option<String>, sqlx::Error> {
    let row = sqlx::query("SELECT CAST(permissions AS CHAR) AS permissions FROM subusers WHERE server_id = ? AND user_id = ? LIMIT 1")
        .bind(server_id)
        .bind(user_id)
        .fetch_optional(pool)
        .await?;
    match row {
        Some(row) => row.try_get("permissions"),
        None => Ok(None),
    }
}

pub async fn is_server_accessible(
    pool: &MySqlPool,
    server: &ServerRow,
    user_id: u32,
    root_admin: bool,
) -> Result<bool, sqlx::Error> {
    if root_admin || server.owner_id == user_id {
        return Ok(true);
    }
    Ok(subuser_permissions(pool, server.id, user_id).await?.is_some())
}

pub async fn list_allocations(
    pool: &MySqlPool,
    server_id: u32,
) -> Result<Vec<AllocationRow>, sqlx::Error> {
    let rows = sqlx::query("SELECT id, ip, ip_alias, port, notes FROM allocations WHERE server_id = ? ORDER BY id ASC")
        .bind(server_id)
        .fetch_all(pool)
        .await?;
    rows.iter().map(AllocationRow::from_row).collect()
}

pub async fn list_egg_variables(
    pool: &MySqlPool,
    server: &ServerRow,
    only_viewable: bool,
) -> Result<Vec<EggVariableRow>, sqlx::Error> {
    let sql = if only_viewable {
        "SELECT ev.id, ev.name, ev.description, ev.env_variable, ev.default_value, ev.user_viewable, ev.user_editable, ev.rules, sv.variable_value AS server_value \
         FROM egg_variables ev LEFT JOIN server_variables sv ON sv.variable_id = ev.id AND sv.server_id = ? \
         WHERE ev.egg_id = ? AND ev.user_viewable = 1 ORDER BY ev.sort_order ASC, ev.id ASC"
    } else {
        "SELECT ev.name, ev.description, ev.env_variable, ev.default_value, ev.user_viewable, ev.user_editable, ev.rules, sv.variable_value AS server_value \
         FROM egg_variables ev LEFT JOIN server_variables sv ON sv.variable_id = ev.id AND sv.server_id = ? \
         WHERE ev.egg_id = ? ORDER BY ev.sort_order ASC, ev.id ASC"
    };
    let rows = sqlx::query(sql)
        .bind(server.id)
        .bind(server.egg_id)
        .fetch_all(pool)
        .await?;
    rows.iter().map(EggVariableRow::from_row).collect()
}

pub async fn list_egg_tags(pool: &MySqlPool, egg_id: u32) -> Result<Vec<String>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT t.slug FROM tags t JOIN taggables tg ON tg.tag_id = t.id \
         WHERE tg.taggable_type = 'egg' AND tg.kind = 'egg' AND tg.taggable_id = ? ORDER BY t.id ASC",
    )
    .bind(egg_id)
    .fetch_all(pool)
    .await?;
    rows.iter().map(|row| row.try_get("slug")).collect()
}

/// Deletes a server row and its dependent rows. Mirrors the panel cleanup before/after Wings deletion.
pub async fn delete_server(pool: &MySqlPool, server_id: u32) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM subusers WHERE server_id = ?")
        .bind(server_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM server_variables WHERE server_id = ?")
        .bind(server_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE allocations SET server_id = NULL WHERE server_id = ?")
        .bind(server_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM servers WHERE id = ?")
        .bind(server_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn create_server(
    pool: &MySqlPool,
    external_id: Option<String>,
    name: &str,
    description: &str,
    owner_id: u32,
    egg_id: u32,
    image: &str,
    startup: &str,
    memory: u32,
    swap: i32,
    disk: u32,
    io: u32,
    cpu: u32,
    threads: Option<String>,
    oom_disabled: bool,
    skip_scripts: bool,
    allocation_id: u32,
    allocation_additional: &[u32],
    database_limit: u32,
    allocation_limit: u32,
    backup_limit: u32,
    environment: &serde_json::Map<String, serde_json::Value>,
) -> Result<ServerRow, sqlx::Error> {
    // node from allocation
    let alloc_row = sqlx::query("SELECT node_id FROM allocations WHERE id = ?")
        .bind(allocation_id)
        .fetch_one(pool)
        .await?;
    let node_id: u32 = alloc_row.try_get("node_id")?;

    let uuid = uuid::Uuid::new_v4().to_string();
    let uuid_short = uuid[..8].to_string();
    let now = chrono::Utc::now();

    let result = sqlx::query(
        "INSERT INTO servers (external_id, uuid, uuidShort, node_id, name, description, status, skip_scripts, owner_id, \
         memory, swap, disk, io, cpu, threads, oom_disabled, allocation_id, egg_id, startup, image, database_limit, \
         allocation_limit, backup_limit, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, 'installing', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&external_id)
    .bind(&uuid)
    .bind(&uuid_short)
    .bind(node_id)
    .bind(name)
    .bind(description)
    .bind(i8::from(skip_scripts))
    .bind(owner_id)
    .bind(memory)
    .bind(swap)
    .bind(disk)
    .bind(io)
    .bind(cpu)
    .bind(&threads)
    .bind(i8::from(oom_disabled))
    .bind(allocation_id)
    .bind(egg_id)
    .bind(startup)
    .bind(image)
    .bind(database_limit)
    .bind(allocation_limit)
    .bind(backup_limit)
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;
    let server_id = result.last_insert_id() as u32;

    // assign allocations
    let mut ids = vec![allocation_id];
    ids.extend_from_slice(allocation_additional);
    for aid in ids {
        sqlx::query("UPDATE allocations SET server_id = ? WHERE id = ?")
            .bind(server_id)
            .bind(aid)
            .execute(pool)
            .await?;
    }

    // store egg variables
    let rows = sqlx::query("SELECT id, env_variable, default_value FROM egg_variables WHERE egg_id = ?")
        .bind(egg_id)
        .fetch_all(pool)
        .await?;
    for r in rows {
        let var_id: u32 = r.try_get("id")?;
        let env_var: String = r.try_get("env_variable")?;
        let default_val: Option<String> = r.try_get("default_value")?;
        let value = environment.get(&env_var)
            .and_then(|v| v.as_str().map(|s| s.to_string()).or_else(|| Some(v.to_string())))
            .or(default_val)
            .unwrap_or_default();
        sqlx::query("INSERT INTO server_variables (server_id, variable_id, variable_value) VALUES (?, ?, ?)")
            .bind(server_id)
            .bind(var_id)
            .bind(value)
            .execute(pool)
            .await?;
    }

    get_server_by_id(pool, server_id).await?.ok_or(sqlx::Error::RowNotFound)
}

pub async fn save_server(pool: &MySqlPool, server: &ServerRow) -> Result<ServerRow, sqlx::Error> {
    let now = chrono::Utc::now();
    sqlx::query(
        "UPDATE servers SET external_id = ?, name = ?, description = ?, status = ?, skip_scripts = ?, owner_id = ?, \
         memory = ?, swap = ?, disk = ?, io = ?, cpu = ?, threads = ?, oom_disabled = ?, allocation_id = ?, egg_id = ?, \
         startup = ?, image = ?, database_limit = ?, allocation_limit = ?, backup_limit = ?, updated_at = ? WHERE id = ?",
    )
    .bind(&server.external_id)
    .bind(&server.name)
    .bind(&server.description)
    .bind(&server.status)
    .bind(i8::from(server.skip_scripts))
    .bind(server.owner_id)
    .bind(server.memory)
    .bind(server.swap)
    .bind(server.disk)
    .bind(server.io)
    .bind(server.cpu)
    .bind(&server.threads)
    .bind(i8::from(server.oom_disabled))
    .bind(server.allocation_id)
    .bind(server.egg_id)
    .bind(&server.startup)
    .bind(&server.image)
    .bind(server.database_limit)
    .bind(server.allocation_limit)
    .bind(server.backup_limit)
    .bind(now)
    .bind(server.id)
    .execute(pool)
    .await?;
    get_server_by_id(pool, server.id).await?.ok_or(sqlx::Error::RowNotFound)
}



pub async fn list_server_databases(pool: &MySqlPool, server_id: u32) -> Result<Vec<ServerDatabaseRow>, sqlx::Error> {
    let rows = sqlx::query("SELECT id, server_id, database_host_id, database, username, remote, password, max_connections, created_at, updated_at FROM databases WHERE server_id = ? ORDER BY id ASC")
        .bind(server_id).fetch_all(pool).await?;
    rows.iter().map(ServerDatabaseRow::from_row).collect()
}

pub async fn get_server_database(pool: &MySqlPool, id: u32) -> Result<Option<ServerDatabaseRow>, sqlx::Error> {
    let row = sqlx::query("SELECT id, server_id, database_host_id, database, username, remote, password, max_connections, created_at, updated_at FROM databases WHERE id = ?")
        .bind(id).fetch_optional(pool).await?;
    row.as_ref().map(ServerDatabaseRow::from_row).transpose()
}

pub async fn create_server_database(
    pool: &MySqlPool,
    server_id: u32,
    host_id: u32,
    database: &str,
    username: &str,
    password_encrypted: &str,
    remote: &str,
    max_connections: i32,
) -> Result<ServerDatabaseRow, sqlx::Error> {
    let now = chrono::Utc::now();
    let result = sqlx::query(
        "INSERT INTO databases (server_id, database_host_id, database, username, remote, password, max_connections, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(server_id).bind(host_id).bind(database).bind(username).bind(remote).bind(password_encrypted).bind(max_connections).bind(now).bind(now)
    .execute(pool).await?;
    let id = result.last_insert_id() as u32;
    get_server_database(pool, id).await?.ok_or(sqlx::Error::RowNotFound)
}

pub async fn delete_server_database(pool: &MySqlPool, id: u32) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM databases WHERE id = ?").bind(id).execute(pool).await?;
    Ok(())
}

pub async fn reset_server_database_password(pool: &MySqlPool, id: u32, password_encrypted: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE databases SET password = ?, updated_at = ? WHERE id = ?")
        .bind(password_encrypted)
        .bind(chrono::Utc::now())
        .bind(id)
        .execute(pool).await?;
    Ok(())
}

pub async fn update_allocation_notes(
    pool: &MySqlPool,
    allocation_id: u32,
    server_id: u32,
    notes: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE allocations SET notes = ?, updated_at = ? WHERE id = ? AND server_id = ?")
        .bind(notes)
        .bind(chrono::Utc::now())
        .bind(allocation_id)
        .bind(server_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn set_primary_allocation(
    pool: &MySqlPool,
    server_id: u32,
    allocation_id: u32,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE servers SET allocation_id = ?, updated_at = ? WHERE id = ?")
        .bind(allocation_id)
        .bind(chrono::Utc::now())
        .bind(server_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn unassign_allocation(
    pool: &MySqlPool,
    server_id: u32,
    allocation_id: u32,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE allocations SET server_id = NULL, updated_at = ? WHERE id = ? AND server_id = ?")
        .bind(chrono::Utc::now())
        .bind(allocation_id)
        .bind(server_id)
        .execute(pool)
        .await?;
    Ok(())
}


pub async fn update_server_variable(pool: &MySqlPool, server_id: u32, variable_id: u32, value: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM server_variables WHERE server_id = ? AND variable_id = ?")
        .bind(server_id).bind(variable_id).execute(pool).await?;
    let now = chrono::Utc::now();
    sqlx::query("INSERT INTO server_variables (server_id, variable_id, variable_value, created_at, updated_at) VALUES (?, ?, ?, ?, ?)")
        .bind(server_id).bind(variable_id).bind(value).bind(now).bind(now).execute(pool).await?;
    Ok(())
}


pub async fn list_servers_by_node(pool: &MySqlPool, node_id: u32) -> Result<Vec<ServerRow>, sqlx::Error> {
    let rows = sqlx::query(&format!("{} {} WHERE s.node_id = ?", SERVER_COLUMNS, SERVER_FROM))
        .bind(node_id)
        .fetch_all(pool)
        .await?;
    rows.iter().map(ServerRow::from_row).collect()
}


pub async fn reset_server_states(pool: &MySqlPool, node_id: u32) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE servers SET status = NULL WHERE node_id = ? AND status IN ('installing','restoring_backup')")
        .bind(node_id)
        .execute(pool)
        .await?;
    Ok(())
}
