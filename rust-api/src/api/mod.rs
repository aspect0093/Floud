use crate::api::handlers::{account, auth, servers, users};
use crate::auth::auth_middleware;
use crate::error::AppError;
use crate::middleware::request_logging_middleware;
use crate::state::AppState;
use axum::{
    middleware,
    routing::{delete, get, post},
    Router,
};

/// Build the Axum application with all API routes, middleware, and shared state.
/// Route structure mirrors the Laravel `routes/api-*.php` files 1:1.
pub fn router(state: AppState) -> Router {
    let api = Router::new()
        // ---- Auth (replaces Sanctum login/register) ----
        .route("/auth/login", post(auth::login))
        .route("/auth/register", post(auth::register))
        .route("/auth/me", get(auth::me))
        // ---- Client account ----
        .route("/client/account", get(account::index))
        .route("/client/account/permissions", get(account::permissions))
        .route("/client/servers", get(account::servers))
        // ---- Client server resources (/api/client/servers/{server}) ----
        .route("/client/servers/:server", get(servers::view))
        .route("/client/servers/:server/power", post(servers::power))
        .route("/client/servers/:server/command", post(servers::command))
        // ---- Application server resources (/api/application/servers) ----
        .route(
            "/application/servers",
            get(servers::index_not_impl).post(servers::create),
        )
        .route(
            "/application/servers/:id",
            get(servers::view).delete(servers::delete),
        );

    // Protected routes require a valid JWT (mirrors `auth:sanctum` / Sanctum guard).
    let protected = api.route_layer(middleware::from_fn(auth_middleware));

    Router::new()
        .merge(protected)
        .layer(middleware::from_fn(request_logging_middleware))
        .with_state(state)
}

/// Placeholder kept for route-parity completeness; the create endpoint handles
/// server creation for both client and application callers.
async fn index_not_impl() -> Result<axum::response::Json<serde_json::Value>, AppError> {
    Ok(axum::response::Json(serde_json::json!({
        "message": "use POST /application/servers to create a server"
    })))
}
