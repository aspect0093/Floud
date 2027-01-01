//! SQL reads for application eggs, tags, external IDs and node allocations.

use crate::models::{
    AppAllocationRow, AppEggVariableRow, EggRow, NodeRow, ServerRow, TagRow, UserRow,
    SERVER_COLUMNS, SERVER_FROM,
};
use sqlx::mysql::MySqlPool;
use sqlx::{MySql, QueryBuilder, Row};

const USER_COLUMNS: &str = "id, external_id, uuid, username, email, name_first, name_last, password, \
    language, root_admin, use_totp, avatar, created_at, updated_at";

const EGG_COLUMNS: &str = "id, uuid, nest_id, author, name, description, CAST(docker_images AS CHAR) AS docker_images, \
    CAST(file_denylist AS CHAR) AS file_denylist, CAST(config_files AS CHAR) AS config_files, \
    CAST(config_startup AS CHAR) AS config_startup, CAST(config_logs AS CHAR) AS config_logs, \
    CAST(config_stop AS CHAR) AS config_stop, config_from, CAST(startup AS CHAR) AS startup, \
    CAST(script_container AS CHAR) AS script_container, copy_script_from, \
    CAST(script_entry AS CHAR) AS script_entry, script_is_privileged, \
    CAST(script_install AS CHAR) AS script_install, created_at, updated_at";

pub struct EggFilters {
    pub name: Option<String>,
    pub tag: Option<String>,
    pub sort: Option<String>,
}

pub async fn list_eggs(
    pool: &MySqlPool,
    filters: &EggFilters,
    page: u32,
    per_page: u32,
) -> Result<(Vec<EggRow>, u64), sqlx::Error> {
    let mut count: QueryBuilder<MySql> = QueryBuilder::new("SELECT COUNT(*) AS total FROM eggs e");
    let mut list: QueryBuilder<MySql> = QueryBuilder::new(format!(
        "SELECT e.{EGG_COLUMNS} FROM eggs e"
    ));
    if let Some(tag) = &filters.tag {
        let join = " WHERE EXISTS (SELECT 1 FROM taggables tg JOIN tags t ON t.id = tg.tag_id \
                    WHERE tg.taggable_id = e.id AND tg.taggable_type = 'egg' AND t.slug = ";
        count.push(join).push_bind(tag.clone()).push(")");
        list.push(join).push_bind(tag.clone()).push(")");
        if let Some(name) = &filters.name {
            count.push(" AND e.name LIKE CONCAT('%', ").push_bind(name.clone()).push(", '%')");
            list.push(" AND e.name LIKE CONCAT('%', ").push_bind(name.clone()).push(", '%')");
        }
    } else if let Some(name) = &filters.name {
        let clause = " WHERE e.name LIKE CONCAT('%', ";
        count.push(clause).push_bind(name.clone()).push(", '%')");
        list.push(clause).push_bind(name.clone()).push(", '%')");
    }

    let order = match filters.sort.as_deref() {
        Some("-name") => "e.name DESC",
        Some("name") => "e.name ASC",
        Some("-id") => "e.id DESC",
        _ => "e.id ASC",
    };
    list.push(format!(" ORDER BY {order} LIMIT "))
        .push_bind(per_page)
        .push(" OFFSET ")
        .push_bind(u64::from(page.saturating_sub(1)) * u64::from(per_page));

    let total: i64 = count.build().fetch_one(pool).await?.try_get("total")?;
    let rows = list.build().fetch_all(pool).await?;
    let items = rows.iter().map(EggRow::from_row).collect::<Result<Vec<_>, _>>()?;
    Ok((items, total.max(0) as u64))
}

pub async fn get_egg(pool: &MySqlPool, id: u32) -> Result<Option<EggRow>, sqlx::Error> {
    let row = sqlx::query(&format!(
        "SELECT {EGG_COLUMNS} FROM eggs WHERE id = ? LIMIT 1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?;
    row.as_ref().map(EggRow::from_row).transpose()
}

pub async fn egg_variables(
    pool: &MySqlPool,
    egg_id: u32,
) -> Result<Vec<AppEggVariableRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, egg_id, name, description, env_variable, default_value, user_viewable, \
         user_editable, rules, sort_order, created_at, updated_at \
         FROM egg_variables WHERE egg_id = ? ORDER BY sort_order ASC, id ASC",
    )
    .bind(egg_id)
    .fetch_all(pool)
    .await?;
    rows.iter().map(AppEggVariableRow::from_row).collect()
}

pub async fn egg_tag_rows(pool: &MySqlPool, egg_id: u32) -> Result<Vec<TagRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT t.id, t.name, t.slug, t.color, t.legacy_nest_id, t.created_at, t.updated_at \
         FROM tags t JOIN taggables tg ON tg.tag_id = t.id \
         WHERE tg.taggable_type = 'egg' AND tg.kind = 'egg' AND tg.taggable_id = ? ORDER BY t.id ASC",
    )
    .bind(egg_id)
    .fetch_all(pool)
    .await?;
    rows.iter().map(TagRow::from_row).collect()
}

pub struct TagFilters {
    pub name: Option<String>,
    pub slug: Option<String>,
    pub legacy_nest_id: Option<String>,
    pub sort: Option<String>,
}

pub async fn list_tags(
    pool: &MySqlPool,
    filters: &TagFilters,
    page: u32,
    per_page: u32,
) -> Result<(Vec<TagRow>, u64), sqlx::Error> {
    let mut count: QueryBuilder<MySql> = QueryBuilder::new("SELECT COUNT(*) AS total FROM tags");
    let mut list: QueryBuilder<MySql> =
        QueryBuilder::new("SELECT id, name, slug, color, legacy_nest_id, created_at, updated_at FROM tags");
    for (index, (column, value)) in [
        filters.name.as_ref().map(|value| ("name", value)),
        filters.slug.as_ref().map(|value| ("slug", value)),
    ]
    .into_iter()
    .flatten()
    .enumerate()
    {
        let keyword = if index == 0 { " WHERE " } else { " AND " };
        let clause = format!("{keyword}{column} LIKE CONCAT('%', ");
        count.push(&clause).push_bind(value.clone()).push(", '%')");
        list.push(&clause).push_bind(value.clone()).push(", '%')");
    }
    if let Some(legacy) = &filters.legacy_nest_id {
        // Spatie exact filter on an integer column; non-numeric input matches nothing.
        let index = usize::from(filters.name.is_some()) + usize::from(filters.slug.is_some());
        let keyword = if index == 0 { " WHERE " } else { " AND " };
        match legacy.trim().parse::<i64>() {
            Ok(value) => {
                let clause = format!("{keyword}legacy_nest_id = ");
                count.push(&clause).push_bind(value);
                list.push(&clause).push_bind(value);
            }
            Err(_) => {
                let clause = format!("{keyword}1 = 0");
                count.push(clause.clone());
                list.push(clause);
            }
        }
    }
    let order = match filters.sort.as_deref() {
        Some("-name") => "name DESC",
        Some("name") => "name ASC",
        Some("-slug") => "slug DESC",
        Some("slug") => "slug ASC",
        Some("-id") => "id DESC",
        _ => "id ASC",
    };
    list.push(format!(" ORDER BY {order} LIMIT "))
        .push_bind(per_page)
        .push(" OFFSET ")
        .push_bind(u64::from(page.saturating_sub(1)) * u64::from(per_page));

    let total: i64 = count.build().fetch_one(pool).await?.try_get("total")?;
    let rows = list.build().fetch_all(pool).await?;
    let items = rows.iter().map(TagRow::from_row).collect::<Result<Vec<_>, _>>()?;
    Ok((items, total.max(0) as u64))
}

pub async fn get_tag(pool: &MySqlPool, id: u32) -> Result<Option<TagRow>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT id, name, slug, color, legacy_nest_id, created_at, updated_at FROM tags WHERE id = ? LIMIT 1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    row.as_ref().map(TagRow::from_row).transpose()
}

pub async fn tag_eggs(pool: &MySqlPool, tag_id: u32) -> Result<Vec<EggRow>, sqlx::Error> {
    let rows = sqlx::query(&format!(
        "SELECT e.{EGG_COLUMNS} FROM eggs e JOIN taggables tg ON tg.taggable_id = e.id \
         WHERE tg.taggable_type = 'egg' AND tg.kind = 'egg' AND tg.tag_id = ? ORDER BY e.id ASC"
    ))
    .bind(tag_id)
    .fetch_all(pool)
    .await?;
    rows.iter().map(EggRow::from_row).collect()
}

pub async fn get_user_by_external_id(
    pool: &MySqlPool,
    external_id: &str,
) -> Result<Option<UserRow>, sqlx::Error> {
    let row = sqlx::query(&format!(
        "SELECT {USER_COLUMNS} FROM users WHERE external_id = ? LIMIT 1"
    ))
    .bind(external_id)
    .fetch_optional(pool)
    .await?;
    row.as_ref().map(UserRow::from_row).transpose()
}

pub async fn get_server_by_external_id(
    pool: &MySqlPool,
    external_id: &str,
) -> Result<Option<ServerRow>, sqlx::Error> {
    let row = sqlx::query(&format!(
        "SELECT {SERVER_COLUMNS} {SERVER_FROM} WHERE s.external_id = ? LIMIT 1"
    ))
    .bind(external_id)
    .fetch_optional(pool)
    .await?;
    row.as_ref().map(ServerRow::from_row).transpose()
}

pub async fn node_allocations(
    pool: &MySqlPool,
    node_id: u32,
    page: u32,
    per_page: u32,
) -> Result<(Vec<AppAllocationRow>, u64), sqlx::Error> {
    let mut count: QueryBuilder<MySql> =
        QueryBuilder::new("SELECT COUNT(*) AS total FROM allocations WHERE node_id = ");
    count.push_bind(node_id);
    let mut list: QueryBuilder<MySql> =
        QueryBuilder::new("SELECT id, ip, ip_alias, port, notes, server_id FROM allocations WHERE node_id = ");
    list.push_bind(node_id);
    list.push(" ORDER BY id ASC LIMIT ")
        .push_bind(per_page)
        .push(" OFFSET ")
        .push_bind(u64::from(page.saturating_sub(1)) * u64::from(per_page));
    let total: i64 = count.build().fetch_one(pool).await?.try_get("total")?;
    let rows = list.build().fetch_all(pool).await?;
    let items = rows.iter().map(AppAllocationRow::from_row).collect::<Result<Vec<_>, _>>()?;
    Ok((items, total.max(0) as u64))
}


pub async fn tag_nodes(pool: &MySqlPool, tag_id: u32) -> Result<Vec<NodeRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT n.id, n.uuid, n.public, n.name, n.description, n.location_id, n.fqdn, n.scheme, \
         n.behind_proxy, n.maintenance_mode, n.memory, n.memory_overallocate, n.disk, \
         n.disk_overallocate, n.upload_size, n.daemonListen, n.daemonSFTP, n.daemonBase, \
         n.created_at, n.updated_at, \
         (SELECT CAST(COALESCE(SUM(s.memory), 0) AS UNSIGNED) FROM servers s WHERE s.node_id = n.id) AS sum_memory, \
         (SELECT CAST(COALESCE(SUM(s.disk), 0) AS UNSIGNED) FROM servers s WHERE s.node_id = n.id) AS sum_disk \
         FROM nodes n JOIN taggables tg ON tg.taggable_id = n.id AND tg.taggable_type = 'node' \
         WHERE tg.tag_id = ? ORDER BY n.id ASC",
    )
    .bind(tag_id)
    .fetch_all(pool)
    .await?;
    rows.iter().map(NodeRow::from_row).collect()
}
