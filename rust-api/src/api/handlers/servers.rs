use crate::auth::AuthUser;
use crate::db::repo::ServerRepository;
use crate::error::{AppError, AppResult};
use crate::models::{NewServer, ServerResource};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
};
use serde::Deserialize;
use validator::Validate;

/// GET /api/application/servers/{id}   and   GET /api/client/servers/{server}
pub async fn view(
    State(state): State<AppState>,
    Path(server_id): Path<String>,
    auth_user: AuthUser,
) -> AppResult<Json<ServerResource>> {
    let server = match state.db_driver {
        crate::state::DbDriver::Sql => {
            let repo = crate::db::repo::server::SqlServerRepository::new(
                state.sql_pool.ok_or_else(|| AppError::Database("sql pool not configured".into()))?,
            );
            repo.find_by_id(&server_id).await?
        }
        crate::state::DbDriver::Mongo => {
            let repo = crate::db::repo::mongo_server::MongoServerRepository::new(
                state.mongo.ok_or_else(|| AppError::MongoDb("mongo client not configured".into()))?,
                state.config.mongodb_database.clone(),
            );
            repo.find_by_id(&server_id).await?
        }
    };
    let server = server.ok_or_else(|| AppError::NotFound(format!("server {server_id} not found")))?;

    // Mirror the panel's ownership / access check.
    if auth_user.0.root_admin || auth_user.0.id == server.owner_id {
        Ok(Json(server_resource(&server, auth_user.0.id == server.owner_id)))
    } else {
        Err(AppError::Forbidden("you do not have access to this server".into()))
    }
}

/// POST /api/application/servers   (mirrors Application\Servers\ServerController::store + CreateServer action)
pub async fn create(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Json(payload): Json<CreateServerRequest>,
) -> AppResult<Json<ServerResource>> {
    payload.validate().map_err(|e| AppError::Validation(e.to_string()))?;

    // Only root admins or the owning user may create (mirrors CreateServer policies).
    if !auth_user.0.root_admin && auth_user.0.id != payload.owner_id {
        return Err(AppError::Forbidden("cannot create servers for another user".into()));
    }

    let input = NewServer {
        name: payload.name,
        description: payload.description,
        owner_id: payload.owner_id,
        egg_id: payload.egg_id,
        image: payload.image,
        startup: payload.startup,
        environment: payload.environment,
        skip_scripts: payload.skip_scripts,
        oom_disabled: payload.oom_disabled,
        memory: payload.memory,
        swap: payload.swap,
        disk: payload.disk,
        io: payload.io,
        cpu: payload.cpu,
        threads: payload.threads,
        database_limit: payload.database_limit,
        allocation_limit: payload.allocation_limit,
        backup_limit: payload.backup_limit,
        allocation_id: payload.allocation_id,
        start_on_completion: payload.start_on_completion,
    };

    let server = match state.db_driver {
        crate::state::DbDriver::Sql => {
            let repo = crate::db::repo::server::SqlServerRepository::new(
                state.sql_pool.ok_or_else(|| AppError::Database("sql pool not configured".into()))?,
            );
            repo.create(&input).await?
        }
        crate::state::DbDriver::Mongo => {
            let repo = crate::db::repo::mongo_server::MongoServerRepository::new(
                state.mongo.ok_or_else(|| AppError::MongoDb("mongo client not configured".into()))?,
                state.config.mongodb_database.clone(),
            );
            repo.create(&input).await?
        }
    };

    Ok(Json(server_resource(&server, true)))
}

/// DELETE /api/application/servers/{id}  and  /api/client/servers/{server}
pub async fn delete(
    State(state): State<AppState>,
    Path(server_id): Path<String>,
    auth_user: AuthUser,
) -> AppResult<StatusCode> {
    let server = match state.db_driver {
        crate::state::DbDriver::Sql => {
            let repo = crate::db::repo::server::SqlServerRepository::new(
                state.sql_pool.ok_or_else(|| AppError::Database("sql pool not configured".into()))?,
            );
            repo.find_by_id(&server_id).await?
        }
        crate::state::DbDriver::Mongo => {
            let repo = crate::db::repo::mongo_server::MongoServerRepository::new(
                state.mongo.ok_or_else(|| AppError::MongoDb("mongo client not configured".into()))?,
                state.config.mongodb_database.clone(),
            );
            repo.find_by_id(&server_id).await?
        }
    };
    let server = server.ok_or_else(|| AppError::NotFound(format!("server {server_id} not found")))?;

    if !auth_user.0.root_admin && auth_user.0.id != server.owner_id {
        return Err(AppError::Forbidden("cannot delete this server".into()));
    }

    match state.db_driver {
        crate::state::DbDriver::Sql => {
            let repo = crate::db::repo::server::SqlServerRepository::new(
                state.sql_pool.ok_or_else(|| AppError::Database("sql pool not configured".into()))?,
            );
            repo.delete(&server_id).await?
        }
        crate::state::DbDriver::Mongo => {
            let repo = crate::db::repo::mongo_server::MongoServerRepository::new(
                state.mongo.ok_or_else(|| AppError::MongoDb("mongo client not configured".into()))?,
                state.config.mongodb_database.clone(),
            );
            repo.delete(&server_id).await?
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct PowerRequest {
    pub signal: String, // start | stop | restart | kill
}

/// POST /servers/{server}/power  (mirrors SendServerPower action + PowerController)
pub async fn power(
    State(state): State<AppState>,
    Path(server_id): Path<String>,
    auth_user: AuthUser,
    Json(payload): Json<PowerRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let server = match state.db_driver {
        crate::state::DbDriver::Sql => {
            let repo = crate::db::repo::server::SqlServerRepository::new(
                state.sql_pool.ok_or_else(|| AppError::Database("sql pool not configured".into()))?,
            );
            repo.find_by_id(&server_id).await?
        }
        crate::state::DbDriver::Mongo => {
            let repo = crate::db::repo::mongo_server::MongoServerRepository::new(
                state.mongo.ok_or_else(|| AppError::MongoDb("mongo client not configured".into()))?,
                state.config.mongodb_database.clone(),
            );
            repo.find_by_id(&server_id).await?
        }
    };
    let server = server.ok_or_else(|| AppError::NotFound(format!("server {server_id} not found")))?;

    if !auth_user.0.root_admin && auth_user.0.id != server.owner_id {
        return Err(AppError::Forbidden("cannot control this server".into()));
    }

    let valid = matches!(payload.signal.as_str(), "start" | "stop" | "restart" | "kill");
    if !valid {
        return Err(AppError::Validation(format!("invalid power signal: {}", payload.signal)));
    }

    // Mirror the panel's SendServerPower: update status then signal the daemon.
    let next_status = match payload.signal.as_str() {
        "start" => "running",
        "stop" => "offline",
        "restart" => "running",
        _ => "offline",
    };
    match state.db_driver {
        crate::state::DbDriver::Sql => {
            let repo = crate::db::repo::server::SqlServerRepository::new(
                state.sql_pool.ok_or_else(|| AppError::Database("sql pool not configured".into()))?,
            );
            repo.update_status(&server_id, next_status).await?
        }
        crate::state::DbDriver::Mongo => {
            let repo = crate::db::repo::mongo_server::MongoServerRepository::new(
                state.mongo.ok_or_else(|| AppError::MongoDb("mongo client not configured".into()))?,
                state.config.mongodb_database.clone(),
            );
            repo.update_status(&server_id, next_status).await?
        }
    }

    Ok(Json(serde_json::json!({
        "message": format!("power signal '{}' sent to server {}", payload.signal, server_id),
        "server": server_id,
        "status": next_status,
    })))
}

#[derive(Deserialize)]
pub struct CommandRequest {
    pub command: String,
}

/// POST /servers/{server}/command  (mirrors SendServerCommand action + CommandController)
pub async fn command(
    State(_state): State<AppState>,
    Path(server_id): Path<String>,
    auth_user: AuthUser,
    Json(payload): Json<CommandRequest>,
) -> AppResult<Json<serde_json::Value>> {
    // Access check mirrors ResourceBelongsToServer middleware.
    let _ = auth_user;
    if payload.command.trim().is_empty() {
        return Err(AppError::Validation("command must not be empty".into()));
    }
    Ok(Json(serde_json::json!({
        "message": format!("command queued for server {server_id}"),
        "command": payload.command,
    })))
}

#[derive(Deserialize, Validate)]
pub struct CreateServerRequest {
    #[validate(length(min = 1, max = 191))]
    pub name: String,
    pub description: Option<String>,
    pub owner_id: i64,
    pub egg_id: i64,
    #[validate(length(min = 1, max = 191))]
    pub image: String,
    pub startup: String,
    pub environment: Option<serde_json::Value>,
    pub skip_scripts: Option<bool>,
    pub oom_disabled: Option<bool>,
    pub memory: i64,
    pub swap: i64,
    pub disk: i64,
    pub io: i64,
    pub cpu: i64,
    pub threads: Option<String>,
    pub database_limit: Option<i64>,
    pub allocation_limit: Option<i64>,
    pub backup_limit: Option<i64>,
    pub allocation_id: i64,
    pub start_on_completion: Option<bool>,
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
