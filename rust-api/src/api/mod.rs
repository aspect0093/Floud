pub mod handlers;

use crate::api::handlers::{
    account, admin, application_servers, auth, backups, client_servers, eggs, files, locations, nodes, remote, servers, tags, users,
};
use crate::state::AppState;
use axum::routing::{delete, get, patch, post, put};
use axum::middleware;
use axum::{Json, Router};
use serde_json::json;
use tower_http::cors::CorsLayer;

async fn health() -> Json<serde_json::Value> {
    Json(json!({ "status": "ok" }))
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        // Direct auth helpers using opaque `floud_` bearer tokens. The panel's browser login stays on the Laravel app.
        .route("/auth/login", post(auth::login))
        .route("/auth/panel/login", post(auth::panel_login))
        .route("/auth/panel/logout", post(auth::panel_logout))
        .route("/auth/register", post(auth::register))
        .route("/auth/me", get(auth::me))
        .route("/auth/logout", post(auth::logout))
        // Admin API (session cookie)
        .route("/api/admin/version", get(admin::version))
        .route("/api/admin/languages", get(admin::languages))
        .route("/api/admin/users", get(admin::users_index).post(admin::users_store))
        .route("/api/admin/users/:user", get(admin::users_view).patch(admin::users_update).delete(admin::users_delete))
        .route("/api/admin/users/:user/disable-2fa", post(admin::users_disable_2fa))
        .route("/api/admin/nodes", get(admin::nodes_index).post(admin::nodes_store))
        .route("/api/admin/nodes/:node", get(admin::nodes_view).patch(admin::nodes_update).delete(admin::nodes_delete))
        .route("/api/admin/locations", get(admin::locations_index).post(admin::locations_store))
        .route("/api/admin/locations/:location", get(admin::locations_view).patch(admin::locations_update).delete(admin::locations_delete))
        .route("/api/admin/tags", get(admin::tags_index))
        .route("/api/admin/tags/:tag", get(admin::tags_view))
        .route("/api/admin/eggs", get(admin::eggs_index))
        .route("/api/admin/eggs/:egg", get(admin::eggs_view))
        .route("/api/admin/servers", get(admin::servers_index))
        .route("/api/admin/servers/:server", get(admin::servers_view).delete(admin::servers_delete))
        .route("/api/admin/nodes/:node/allocations", get(admin::allocations_index))
        .route("/api/admin/allocations", post(admin::allocations_store))
        .route("/api/admin/allocations/:allocation", get(admin::allocations_view).delete(admin::allocations_delete))
        // Client API (API keys issued by the panel).
        .route("/api/client", get(account::list_servers))
        .route("/api/client/permissions", get(account::permissions))
        .route("/api/client/account", get(account::index))
        .route("/api/client/account/email", put(account::update_email))
        .route("/api/client/account/password", put(account::update_password))
        .route("/api/client/account/two-factor", get(account::two_factor_index).post(account::two_factor_store))
        .route("/api/client/account/two-factor/disable", post(account::two_factor_delete))
        .route("/api/client/account/ssh-keys", get(account::ssh_keys_index).post(account::ssh_keys_store))
        .route("/api/client/account/ssh-keys/remove", post(account::ssh_keys_delete))
        .route("/api/client/account/activity", get(account::activity_index))
        .route(
            "/api/client/account/api-keys",
            get(account::api_keys_index).post(account::api_keys_store),
        )
        .route(
            "/api/client/account/api-keys/:identifier",
            delete(account::api_keys_delete),
        )
        // Remote daemon API
        .route("/api/remote/sftp/auth", post(remote::sftp_auth))
        .route("/api/remote/servers", get(remote::servers_list))
        .route("/api/remote/servers/reset", post(remote::reset_state))
        .route("/api/remote/servers/:uuid", get(remote::server_details))
        .route("/api/remote/servers/:uuid/install", get(remote::install_index).post(remote::install_store))
        .route("/api/remote/servers/:uuid/transfer/failure", post(remote::transfer_failure))
        .route("/api/remote/servers/:uuid/transfer/success", post(remote::transfer_success))
        .route("/api/remote/activity", post(remote::activity))
        .route("/api/remote/backups/:backup", get(remote::backup_upload).post(remote::backup_status))
        .route("/api/remote/backups/:backup/restore", post(remote::backup_restore))
        .route("/api/client/servers/:server", get(servers::client_view))
        .route("/api/client/servers/:server/power", post(servers::power))
        .route("/api/client/servers/:server/command", post(servers::command))
        .route("/api/client/servers/:server/startup", get(client_servers::startup))
        .route(
            "/api/client/servers/:server/startup/variable",
            put(client_servers::startup_variable_update),
        )
        .route(
            "/api/client/servers/:server/settings/rename",
            post(client_servers::settings_rename),
        )
        .route(
            "/api/client/servers/:server/settings/reinstall",
            post(client_servers::settings_reinstall),
        )
        .route(
            "/api/client/servers/:server/settings/docker-image",
            put(client_servers::settings_docker_image),
        )
        .route(
            "/api/client/servers/:server/network/allocations",
            get(client_servers::network_allocations),
        )
        .route(
            "/api/client/servers/:server/network/allocations/:allocation",
            post(client_servers::network_allocation_update).delete(client_servers::network_allocation_delete),
        )
        .route(
            "/api/client/servers/:server/network/allocations/:allocation/primary",
            post(client_servers::network_allocation_primary),
        )
        .route(
            "/api/client/servers/:server/users",
            get(client_servers::subusers).post(client_servers::subuser_store),
        )
        .route(
            "/api/client/servers/:server/users/:user",
            post(client_servers::subuser_update).delete(client_servers::subuser_delete),
        )
        .route(
            "/api/client/servers/:server/schedules",
            get(client_servers::schedules).post(client_servers::schedule_store),
        )
        .route("/api/client/servers/:server/files/list", get(files::directory))
        .route("/api/client/servers/:server/files/contents", get(files::contents))
        .route("/api/client/servers/:server/files/download", get(files::download))
        .route("/api/client/servers/:server/files/upload", get(files::upload_url))
        .route("/api/client/servers/:server/files/rename", put(files::rename))
        .route("/api/client/servers/:server/files/copy", post(files::copy))
        .route("/api/client/servers/:server/files/write", post(files::write_file))
        .route("/api/client/servers/:server/files/compress", post(files::compress))
        .route("/api/client/servers/:server/files/decompress", post(files::decompress))
        .route("/api/client/servers/:server/files/delete", post(files::delete))
        .route("/api/client/servers/:server/files/create-folder", post(files::create_folder))
        .route("/api/client/servers/:server/files/chmod", post(files::chmod))
        // Backups
        .route("/api/client/servers/:server/backups", get(backups::list).post(backups::store))
        .route("/api/client/servers/:server/backups/:backup", get(backups::view).delete(backups::delete))
        .route("/api/client/servers/:server/backups/:backup/download", get(backups::download))
        .route("/api/client/servers/:server/backups/:backup/lock", post(backups::toggle_lock))
        .route("/api/client/servers/:server/backups/:backup/restore", post(backups::restore))        .route(
            "/api/client/servers/:server/schedules/:schedule",
            get(client_servers::schedule_view).post(client_servers::schedule_update).delete(client_servers::schedule_delete),
        )
        .route(
            "/api/client/servers/:server/schedules/:schedule/execute",
            post(client_servers::schedule_execute),
        )
        .route(
            "/api/client/servers/:server/schedules/:schedule/tasks",
            post(client_servers::task_store),
        )
        .route(
            "/api/client/servers/:server/schedules/:schedule/tasks/:task",
            post(client_servers::task_update).delete(client_servers::task_delete),
        )
        // Application API (root administrators).
        .route("/api/application/users", get(users::index).post(users::store))
        .route(
            "/api/application/users/:user",
            get(users::view).patch(users::update).delete(users::delete),
        )
        .route("/api/application/servers", get(application_servers::index).post(application_servers::store))
        .route(
            "/api/application/servers/:server/details",
            patch(application_servers::details),
        )
        .route(
            "/api/application/servers/:server/build",
            patch(application_servers::build),
        )
        .route(
            "/api/application/servers/:server/startup",
            patch(application_servers::startup),
        )
        .route(
            "/api/application/servers/:server/suspend",
            post(application_servers::suspend),
        )
        .route(
            "/api/application/servers/:server/unsuspend",
            post(application_servers::unsuspend),
        )
        .route(
            "/api/application/servers/:server/reinstall",
            post(application_servers::reinstall),
        )
        .route(
            "/api/application/servers/:server/databases",
            get(application_servers::databases_index).post(application_servers::database_store),
        )
        .route(
            "/api/application/servers/:server/databases/:database",
            get(application_servers::database_view).delete(application_servers::database_delete),
        )
        .route(
            "/api/application/servers/:server/databases/:database/reset-password",
            post(application_servers::database_reset_password),
        )
        .route(
            "/api/application/servers/:server",
            get(application_servers::view).delete(application_servers::delete),
        )
        .route(
            "/api/application/servers/:server/force",
            delete(application_servers::delete),
        )
        .route("/api/application/locations", get(locations::index).post(locations::store))
        .route(
            "/api/application/locations/:location",
            get(locations::view)
                .patch(locations::update)
                .put(locations::update)
                .delete(locations::delete),
        )
        .route("/api/application/eggs", get(eggs::index))
        .route("/api/application/eggs/:egg", get(eggs::view))
        .route("/api/application/tags", get(tags::index))
        .route("/api/application/tags/:tag", get(tags::view))
        .route(
            "/api/application/users/external/:external_id",
            get(users::external_view),
        )
        .route(
            "/api/application/servers/external/:external_id",
            get(application_servers::external_view),
        )
        .route("/api/application/nodes/deployable", get(nodes::deployable))
        .route("/api/application/nodes", get(nodes::index).post(nodes::store))
        .route(
            "/api/application/nodes/:node/configuration",
            get(nodes::configuration),
        )
        .route(
            "/api/application/nodes/:node/allocations",
            get(nodes::allocations).post(nodes::allocations_store),
        )
        .route(
            "/api/application/nodes/:node/allocations/:allocation",
            delete(nodes::allocation_delete),
        )
        .route(
            "/api/application/nodes/:node",
            get(nodes::view).patch(nodes::update).delete(nodes::delete),
        )
        .layer(middleware::from_fn_with_state(
            state.clone(),
            crate::cache::response_cache_middleware,
        ))
        .layer(CorsLayer::permissive())
        .with_state(state)
}
