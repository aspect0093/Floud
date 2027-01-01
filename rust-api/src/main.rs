use rust_api::cache::Cache;
use rust_api::{api::router, config::Config, db::Database, state::AppState};
use std::net::SocketAddr;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::new(
            std::env::var("RUST_LOG").unwrap_or_else(|_| "rust_api=info".into()),
        ))
        .with(tracing_subscriber::fmt::layer())
        .init();

    let config = match Config::from_env() {
        Ok(config) => std::sync::Arc::new(config),
        Err(error) => {
            eprintln!("failed to load config: {error}");
            std::process::exit(1);
        }
    };

    let db = match Database::connect(&config).await {
        Ok(db) => db,
        Err(error) => {
            eprintln!("failed to connect to database: {error}");
            std::process::exit(1);
        }
    };
    if let Err(error) = db.ensure_auth_storage().await {
        eprintln!("failed to prepare auth storage: {error}");
        std::process::exit(1);
    }
    let cache = match Cache::connect(&config).await {
        Ok(cache) => cache,
        Err(error) => {
            eprintln!("failed to start cache layer: {error}");
            std::process::exit(1);
        }
    };
    tracing::info!(
        database_driver = db.backend_name(),
        cache_layer = cache.layer_name(),
        cache_ttl_seconds = config.cache_ttl_seconds,
        port = config.port,
        "rust-api ready"
    );

    let addr: SocketAddr = format!("{}:{}", config.host, config.port)
        .parse()
        .expect("invalid HOST/PORT config");
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind address");

    tracing::info!("rust-api listening on http://{addr}");
    axum::serve(
        listener,
        router(AppState {
            db,
            config: config.clone(),
            cache,
        }),
    )
    .await
    .expect("server error");
}
