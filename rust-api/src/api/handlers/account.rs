use crate::auth::AuthUser;
use crate::db::repo::ServerRepository;
use crate::error::AppResult;
use crate::models::ServerResource;
use crate::state::AppState;
use axum::extract::State;
use axum::response::Json;

/// GET /api/client/account  (mirrors Client\AccountController::index)
pub async fn index(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<serde_json::Value>> {
    let user = &auth_user.0;

    // Determine if the user owns any servers (mirrors ownership check in resources).
    let owns_server = match state.db_driver {
        crate::state::DbDriver::Sql => {
            let repo = crate::db::repo::server::SqlServerRepository::new(
                state.sql_pool.ok_or_else(|| crate::error::AppError::Database("sql pool not configured".into()))?,
            );
            !repo.find_by_owner(&user.id.to_string()).await?.is_empty()
        }
        crate::state::DbDriver::Mongo => {
            let repo = crate::db::repo::mongo_server::MongoServerRepository::new(
                state.mongo.ok_or_else(|| crate::error::AppError::MongoDb("mongo client not configured".into()))?,
                state.config.mongodb_database.clone(),
            );
            !repo.find_by_owner(&user.id.to_string()).await?.is_empty()
        }
    };

    let body = serde_json::json!({
        "id": user.id,
        "uuid": user.uuid,
        "username": user.username,
        "email": user.email,
        "root_admin": user.root_admin,
        "owns_server": owns_server,
    });
    Ok(Json(body))
}

/// GET /api/client/account/permissions  (mirrors Client\ClientController::permissions)
pub async fn permissions(
    State(_state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<serde_json::Value>> {
    let perms = if auth_user.0.root_admin {
        vec!["*"]
    } else {
        // A non-admin client user holds the permissions granted to them; default to the
        // standard client permission set mirroring the panel's client permissions.
        vec![
            "server.list",
            "server.view",
            "server.create",
            "server.control.start",
            "server.control.stop",
            "server.control.restart",
            "server.control.console",
            "server.settings.edit",
        ]
    };
    Ok(Json(serde_json::json!({ "permissions": perms })))
}

/// GET /api/client/servers  (mirrors Client\Servers\ServerController index via list)
pub async fn servers(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<Vec<ServerResource>>> {
    let servers = match state.db_driver {
        crate::state::DbDriver::Sql => {
            let repo = crate::db::repo::server::SqlServerRepository::new(
                state.sql_pool.ok_or_else(|| crate::error::AppError::Database("sql pool not configured".into()))?,
            );
            repo.find_by_owner(&auth_user.0.id.to_string()).await?
        }
        crate::state::DbDriver::Mongo => {
            let repo = crate::db::repo::mongo_server::MongoServerRepository::new(
                state.mongo.ok_or_else(|| crate::error::AppError::MongoDb("mongo client not configured".into()))?,
                state.config.mongodb_database.clone(),
            );
            repo.find_by_owner(&auth_user.0.id.to_string()).await?
        }
    };
    let resources: Vec<ServerResource> = servers.iter().map(|s| server_resource(s, true)).collect();
    Ok(Json(resources))
}

fn server_resource(server: &crate::models::Server, is_owner: bool) -> ServerResource {
    ServerResource {
        server_owner: is_owner,
        identifier: format!("serv_{}", server.uuid),
        deprecated_uuid_short: Some(server.uuid_short.clone()),
        server_identifier: server.uuid_short.clone(),
        internal_id: server.id,
        uuid: server.uuid.to_string(),
        name: server.name.clone(),
        node: None,
        is_node_under_maintenance: false,
        upload_size: None,
        sftp_details: None,
        description: server.description.clone(),
        limits: crate::models::ServerLimits {
            memory: server.memory,
            swap: server.swap,
            disk: server.disk,
            io: server.io,
            cpu: server.cpu,
            threads: server.threads.clone(),
            oom_disabled: server.oom_disabled,
        },
        invocation: None,
        docker_image: server.image.clone(),
        egg_features: Vec::new(),
        egg_tags: Vec::new(),
        feature_limits: crate::models::FeatureLimits {
            databases: server.database_limit,
            allocations: server.allocation_limit,
            backups: server.backup_limit,
        },
        status: server.status.clone(),
        is_suspended: server.is_suspended,
        is_installing: server.status == "installing",
        is_transferring: false,
        skip_scripts: server.skip_scripts,
    }
}
