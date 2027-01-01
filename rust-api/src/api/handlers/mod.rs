pub mod account;
pub mod admin;
pub mod backups;
pub mod application_servers;
pub mod auth;
pub mod client_servers;
pub mod eggs;
pub mod files;
pub mod locations;
pub mod nodes;
pub mod remote;
pub mod servers;
pub mod tags;
pub mod users;

use crate::auth::AuthContext;
use crate::error::{ApiError, ApiResult};
use crate::models::{AllocationRow, EggVariableRow, ServerRow};
use crate::resources::{server_client_resource, ClientServerView};
use crate::state::AppState;
use axum::extract::rejection::JsonRejection;
use axum::Json;
use serde_json::{Map, Value};
use std::collections::HashMap;

pub fn page_params(query: &HashMap<String, String>) -> (u32, u32) {
    let page = query
        .get("page")
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(1)
        .max(1);
    let per_page = query
        .get("per_page")
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(50)
        .clamp(1, 100);
    (page, per_page)
}

pub fn json_object(payload: Result<Json<Value>, JsonRejection>) -> ApiResult<Map<String, Value>> {
    match payload {
        Ok(Json(Value::Object(map))) => Ok(map),
        Ok(_) => Err(ApiError::validation("The request body must be a JSON object.")),
        Err(rejection) => Err(ApiError::validation(format!(
            "The request body is invalid: {rejection}"
        ))),
    }
}

pub fn query_filter(query: &HashMap<String, String>, key: &str) -> Option<String> {
    query
        .get(&format!("filter[{key}]"))
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Resolve `User::permissionsOn($server)` as documented by the panel.
pub async fn user_permissions_on(
    state: &AppState,
    auth: &AuthContext,
    server: &ServerRow,
) -> ApiResult<Vec<String>> {
    if auth.user.root_admin || auth.user.id == server.owner_id {
        let mut permissions = vec!["*".to_string()];
        if auth.user.root_admin {
            permissions.push("admin.websocket.errors".into());
            permissions.push("admin.websocket.install".into());
            permissions.push("admin.websocket.transfer".into());
        }
        return Ok(permissions);
    }
    let raw = state.db.subuser_permissions(server.id, auth.user.id)
        .await?
        .unwrap_or_else(|| "[]".to_string());
    Ok(serde_json::from_str::<Vec<String>>(&raw).unwrap_or_default())
}

pub struct LoadedServerView {
    pub allocations: Vec<AllocationRow>,
    pub variables: Vec<EggVariableRow>,
    pub egg_tags: Vec<String>,
    pub permissions: Vec<String>,
}

pub async fn load_server_view(
    state: &AppState,
    auth: &AuthContext,
    server: &ServerRow,
) -> ApiResult<LoadedServerView> {
    let allocations = state.db.list_allocations(server.id).await?;
    let variables = state.db.list_egg_variables(server, false).await?;
    let egg_tags = state.db.list_egg_tags(server.egg_id).await?;
    let permissions = user_permissions_on(state, auth, server).await?;
    Ok(LoadedServerView {
        allocations,
        variables,
        egg_tags,
        permissions,
    })
}

pub fn client_server_json(
    state: &AppState,
    auth: &AuthContext,
    server: &ServerRow,
    view: &LoadedServerView,
) -> Value {
    server_client_resource(&ClientServerView {
        server,
        user: &auth.user,
        allocations: &view.allocations,
        variables: &view.variables,
        egg_tags: &view.egg_tags,
        user_permissions: view.permissions.clone(),
        use_new_identifiers: state.config.use_server_identifiers,
    })
}


/// Mirrors the client permission check in `ClientApiRequest::authorize()`.
/// Root admins and the server owner get `*`; subusers get their stored permission list.
pub async fn require_server_permission(
    state: &AppState,
    auth: &AuthContext,
    server: &ServerRow,
    permission: &str,
) -> ApiResult<Vec<String>> {
    let permissions = user_permissions_on(state, auth, server).await?;
    if !permissions
        .iter()
        .any(|value| value == "*" || value == permission)
    {
        return Err(ApiError::unauthorized_action());
    }
    Ok(permissions)
}
