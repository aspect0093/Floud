use crate::models::{AppAllocationRow, NodeRow};
use sqlx::mysql::MySqlPool;
use sqlx::{MySql, QueryBuilder, Row};

const NODE_SELECT: &str = "SELECT n.id, n.uuid, n.public, n.name, n.description, n.location_id, n.fqdn, \
    n.scheme, n.behind_proxy, n.maintenance_mode, n.memory, n.memory_overallocate, n.disk, \
    n.disk_overallocate, n.upload_size, n.daemonListen, n.daemonSFTP, n.daemonBase, n.daemon_token_id, n.daemon_token, n.created_at, \
    n.updated_at, CAST(COALESCE(s.sum_memory, 0) AS UNSIGNED) AS sum_memory, CAST(COALESCE(s.sum_disk, 0) AS UNSIGNED) AS sum_disk \
    FROM nodes n LEFT JOIN (SELECT node_id, SUM(memory) AS sum_memory, SUM(disk) AS sum_disk \
    FROM servers GROUP BY node_id) s ON s.node_id = n.id";

pub async fn list_nodes(
    pool: &MySqlPool,
    page: u32,
    per_page: u32,
) -> Result<(Vec<NodeRow>, u64), sqlx::Error> {
    let mut count: QueryBuilder<MySql> = QueryBuilder::new("SELECT COUNT(*) AS total FROM nodes");
    let mut list: QueryBuilder<MySql> = QueryBuilder::new(NODE_SELECT);
    let offset = u64::from(page.saturating_sub(1)) * u64::from(per_page);
    count.push(" ORDER BY 1");
    list.push(" ORDER BY n.id ASC LIMIT ")
        .push_bind(per_page)
        .push(" OFFSET ")
        .push_bind(offset);

    let total: i64 = count.build().fetch_one(pool).await?.try_get("total")?;
    let rows = list.build().fetch_all(pool).await?;
    let items = rows.iter().map(NodeRow::from_row).collect::<Result<Vec<_>, _>>()?;
    Ok((items, total.max(0) as u64))
}

pub async fn get_node_by_token_id(pool: &MySqlPool, token_id: &str) -> Result<Option<NodeRow>, sqlx::Error> {
    let row = sqlx::query(&format!("{NODE_SELECT} WHERE n.daemon_token_id = ? LIMIT 1"))
        .bind(token_id)
        .fetch_optional(pool)
        .await?;
    row.as_ref().map(NodeRow::from_row).transpose()
}

pub async fn get_node(pool: &MySqlPool, id: u32) -> Result<Option<NodeRow>, sqlx::Error> {
    let row = sqlx::query(&format!("{NODE_SELECT} WHERE n.id = ? LIMIT 1"))
        .bind(id)
        .fetch_optional(pool)
        .await?;
    row.as_ref().map(NodeRow::from_row).transpose()
}

use chrono::Utc;
use uuid::Uuid;

pub struct NodeCreate {
    pub public: bool,
    pub name: String,
    pub description: Option<String>,
    pub location_id: u32,
    pub fqdn: String,
    pub scheme: String,
    pub behind_proxy: bool,
    pub maintenance_mode: bool,
    pub memory: u32,
    pub memory_overallocate: i32,
    pub disk: u32,
    pub disk_overallocate: i32,
    pub upload_size: u32,
    pub daemon_base: String,
    pub daemon_sftp: u16,
    pub daemon_listen: u16,
    pub daemon_token_id: String,
    pub daemon_token: String,
}

pub async fn create_node(pool: &MySqlPool, input: &NodeCreate) -> Result<NodeRow, sqlx::Error> {
    let uuid = Uuid::new_v4().to_string();
    let now = Utc::now();
    let result = sqlx::query(
        "INSERT INTO nodes (uuid, public, name, description, location_id, fqdn, scheme, behind_proxy, maintenance_mode, \
         memory, memory_overallocate, disk, disk_overallocate, upload_size, daemon_base, daemonSFTP, daemonListen, \
         daemon_token_id, daemon_token, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&uuid)
    .bind(u8::from(input.public))
    .bind(&input.name)
    .bind(&input.description)
    .bind(input.location_id)
    .bind(&input.fqdn)
    .bind(&input.scheme)
    .bind(i8::from(input.behind_proxy))
    .bind(i8::from(input.maintenance_mode))
    .bind(input.memory)
    .bind(input.memory_overallocate)
    .bind(input.disk)
    .bind(input.disk_overallocate)
    .bind(input.upload_size)
    .bind(&input.daemon_base)
    .bind(input.daemon_sftp)
    .bind(input.daemon_listen)
    .bind(&input.daemon_token_id)
    .bind(&input.daemon_token)
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;
    let id = result.last_insert_id() as u32;
    get_node(pool, id).await?.ok_or(sqlx::Error::RowNotFound)
}

pub async fn save_node(pool: &MySqlPool, node: &NodeRow) -> Result<NodeRow, sqlx::Error> {
    let now = Utc::now();
    sqlx::query(
        "UPDATE nodes SET public = ?, name = ?, description = ?, location_id = ?, fqdn = ?, scheme = ?, \
         behind_proxy = ?, maintenance_mode = ?, memory = ?, memory_overallocate = ?, disk = ?, \
         disk_overallocate = ?, upload_size = ?, daemon_base = ?, daemonSFTP = ?, daemonListen = ?, \
         daemon_token_id = ?, daemon_token = ?, updated_at = ? WHERE id = ?",
    )
    .bind(u8::from(node.public))
    .bind(&node.name)
    .bind(&node.description)
    .bind(node.location_id)
    .bind(&node.fqdn)
    .bind(&node.scheme)
    .bind(i8::from(node.behind_proxy))
    .bind(i8::from(node.maintenance_mode))
    .bind(node.memory)
    .bind(node.memory_overallocate)
    .bind(node.disk)
    .bind(node.disk_overallocate)
    .bind(node.upload_size)
    .bind(&node.daemon_base)
    .bind(node.daemon_sftp)
    .bind(node.daemon_listen)
    .bind(&node.daemon_token_id)
    .bind(&node.daemon_token)
    .bind(now)
    .bind(node.id)
    .execute(pool)
    .await?;
    get_node(pool, node.id).await?.ok_or(sqlx::Error::RowNotFound)
}

pub async fn delete_node(pool: &MySqlPool, id: u32) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM nodes WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn count_servers_by_node(pool: &MySqlPool, node_id: u32) -> Result<u64, sqlx::Error> {
    let row = sqlx::query("SELECT COUNT(*) AS total FROM servers WHERE node_id = ?")
        .bind(node_id)
        .fetch_one(pool)
        .await?;
    Ok(row.try_get::<i64, _>("total").unwrap_or(0).max(0) as u64)
}


pub async fn create_allocation(pool: &MySqlPool, node_id: u32, ip: &str, ip_alias: Option<&str>, port: u16) -> Result<AppAllocationRow, sqlx::Error> {
    let result = sqlx::query("INSERT INTO allocations (node_id, ip, ip_alias, port, notes, server_id) VALUES (?, ?, ?, ?, NULL, NULL)")
        .bind(node_id).bind(ip).bind(ip_alias).bind(port).execute(pool).await?;
    let id = result.last_insert_id() as u32;
    let row = sqlx::query("SELECT id, ip, ip_alias, port, notes, server_id FROM allocations WHERE id = ?")
        .bind(id).fetch_one(pool).await?;
    AppAllocationRow::from_row(&row)
}

pub async fn delete_allocation(pool: &MySqlPool, id: u32) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM allocations WHERE id = ?").bind(id).execute(pool).await?;
    Ok(())
}


pub async fn get_allocation(pool: &MySqlPool, id: u32) -> Result<Option<AppAllocationRow>, sqlx::Error> {
    let row = sqlx::query("SELECT id, ip, ip_alias, port, notes, server_id FROM allocations WHERE id = ?")
        .bind(id).fetch_optional(pool).await?;
    match row { Some(r) => Ok(Some(AppAllocationRow::from_row(&r)?)), None => Ok(None) }
}
