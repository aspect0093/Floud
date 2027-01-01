use rust_api::db::migrate::import_sql_to_mongo;
use rust_api::db::mongo::MongoDb;
use sqlx::mysql::MySqlPoolOptions;

/// Copy the panel's MySQL data into MongoDB so the Rust API can run with
/// `DATABASE_DRIVER=mongo`.
///
/// Usage: `migrate-mongo <mysql-url> <mongodb-url>`
/// Or set `MIGRATE_SQL_URL` and `MIGRATE_MONGO_URL`.
#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let sql_url = args
        .first()
        .cloned()
        .or_else(|| std::env::var("MIGRATE_SQL_URL").ok().filter(|v| !v.is_empty()));
    let mongo_url = args
        .get(1)
        .cloned()
        .or_else(|| std::env::var("MIGRATE_MONGO_URL").ok().filter(|v| !v.is_empty()));

    let (Some(sql_url), Some(mongo_url)) = (sql_url, mongo_url) else {
        eprintln!("usage: migrate-mongo <mysql-url> <mongodb-url>");
        eprintln!("   or: MIGRATE_SQL_URL=mysql://... MIGRATE_MONGO_URL=mongodb://host:27017/panel migrate-mongo");
        std::process::exit(2);
    };

    let pool = match MySqlPoolOptions::new()
        .max_connections(4)
        .connect(&sql_url)
        .await
    {
        Ok(pool) => pool,
        Err(error) => {
            eprintln!("failed to connect to MySQL: {error}");
            std::process::exit(1);
        }
    };
    let mongo = match MongoDb::connect(&mongo_url).await {
        Ok(mongo) => mongo,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    };
    match import_sql_to_mongo(&pool, &mongo, true).await {
        Ok(()) => println!("migration complete -> {mongo_url}"),
        Err(error) => {
            eprintln!("migration failed: {error}");
            std::process::exit(1);
        }
    }
}
