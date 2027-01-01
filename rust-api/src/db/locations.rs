use crate::models::LocationRow;
use sqlx::mysql::MySqlPool;
use sqlx::{MySql, QueryBuilder, Row};

const LOCATION_COLUMNS: &str = "id, short, `long`, created_at, updated_at";

pub async fn list_locations(
    pool: &MySqlPool,
    page: u32,
    per_page: u32,
) -> Result<(Vec<LocationRow>, u64), sqlx::Error> {
    let mut count: QueryBuilder<MySql> = QueryBuilder::new("SELECT COUNT(*) AS total FROM locations");
    let mut list: QueryBuilder<MySql> =
        QueryBuilder::new(format!("SELECT {LOCATION_COLUMNS} FROM locations"));
    let offset = u64::from(page.saturating_sub(1)) * u64::from(per_page);
    count.push(" ORDER BY 1");
    list.push(" ORDER BY id ASC LIMIT ")
        .push_bind(per_page)
        .push(" OFFSET ")
        .push_bind(offset);

    let total: i64 = count.build().fetch_one(pool).await?.try_get("total")?;
    let rows = list.build().fetch_all(pool).await?;
    let items = rows.iter().map(LocationRow::from_row).collect::<Result<Vec<_>, _>>()?;
    Ok((items, total.max(0) as u64))
}

pub async fn get_location(pool: &MySqlPool, id: u32) -> Result<Option<LocationRow>, sqlx::Error> {
    let row = sqlx::query(&format!(
        "SELECT {LOCATION_COLUMNS} FROM locations WHERE id = ? LIMIT 1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?;
    row.as_ref().map(LocationRow::from_row).transpose()
}

pub async fn create_location(
    pool: &MySqlPool,
    short: &str,
    long: Option<&str>,
) -> Result<LocationRow, sqlx::Error> {
    let now = chrono::Utc::now();
    let result = sqlx::query(
        "INSERT INTO locations (short, `long`, created_at, updated_at) VALUES (?, ?, ?, ?)",
    )
    .bind(short)
    .bind(long)
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;
    let id = result.last_insert_id() as u32;
    get_location(pool, id)
        .await?
        .ok_or(sqlx::Error::RowNotFound)
}

pub async fn save_location(pool: &MySqlPool, location: &LocationRow) -> Result<LocationRow, sqlx::Error> {
    let now = chrono::Utc::now();
    sqlx::query("UPDATE locations SET short = ?, `long` = ?, updated_at = ? WHERE id = ?")
        .bind(&location.short)
        .bind(&location.long)
        .bind(now)
        .bind(location.id)
        .execute(pool)
        .await?;
    get_location(pool, location.id)
        .await?
        .ok_or(sqlx::Error::RowNotFound)
}

pub async fn delete_location(pool: &MySqlPool, id: u32) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM locations WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}
