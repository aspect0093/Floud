use crate::{api::router, db::connect, state::AppState};
use axum::{
    extract::Host,
    routing::get,
    Router,
};
use std::net::SocketAddr;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() {
    // Initialize structured logging (RUST_LOG controls verbosity, e.g. RUST_LOG=debug).
    tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::new(
            std::env::var("RUST_LOG").unwrap_or_else(|_| "rust_api=info,tower_http=info".into()),
        ))
        .with(tracing_subscriber::fmt::layer())
        .init();

    let config = match crate::config::Config::from_env() {
        Ok(c) => std::sync::Arc::new(c),
        Err(e) => {
            tracing::error!("failed to load config: {e}");
            std::process::exit(1);
        }
    };

    let state = match connect(config.clone()).await {
        Ok(s) => s,
        Err(e) => {
            tracing::error!("failed to establish database connections: {e}");
            std::process::exit(1);
        }
    };

    let app = router(state);

    let addr: SocketAddr = format!("{}:{}", config.host, config.port)
        .parse()
        .expect("invalid HOST/PORT config");

    tracing::info!("rust-api listening on http://{addr}");
    tracing::info!("routes: GET/POST /auth/*, /client/*, /application/*");

    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
