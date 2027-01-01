use crate::api::handlers::servers::find_accessible_server;
use crate::api::handlers::{json_object, require_server_permission};
use crate::auth::ClientAuth;
use crate::error::{ApiError, ApiResult};
use crate::resources::{
    allocation_client_json, client_subuser_json, schedule_json, task_json, startup_command, variable_json,
};
use crate::state::AppState;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Value};

/// GET /api/client/servers/{server}/startup
pub async fn startup(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "startup.read").await?;
    let variables = state.db.list_egg_variables(&server, true).await?;
    let allocations = state.db.list_allocations(server.id).await?;
    let egg = state
        .db
        .get_egg(server.egg_id)
        .await?
        .ok_or_else(|| ApiError::internal("server egg is missing"))?;
    let docker_images = egg
        .docker_images
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .filter(|value| value.is_object())
        .unwrap_or_else(|| json!({}));
    let rendered = startup_command(&server, &allocations, &variables, false);
    let data: Vec<Value> = variables.iter().map(variable_json).collect();
    Ok(Json(json!({
        "object": "list",
        "data": data,
        "meta": {
            "startup_command": rendered,
            "docker_images": docker_images,
            "raw_startup_command": server.startup,
        }
    })))
}

/// GET /api/client/servers/{server}/network/allocations
pub async fn network_allocations(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "allocation.read").await?;
    let allocations = state.db.list_allocations(server.id).await?;
    let data: Vec<Value> = allocations
        .iter()
        .map(|allocation| allocation_client_json(allocation, allocation.id == server.allocation_id))
        .collect();
    Ok(Json(json!({ "object": "list", "data": data })))
}

/// GET /api/client/servers/{server}/users
pub async fn subusers(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "user.read").await?;
    let subusers = state.db.list_subusers(server.id).await?;
    let data: Vec<Value> = subusers
        .iter()
        .map(|subuser| client_subuser_json(&subuser.user, &subuser.permissions))
        .collect();
    Ok(Json(json!({ "object": "list", "data": data })))
}

/// GET /api/client/servers/{server}/schedules
pub async fn schedules(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "schedule.read").await?;
    let schedules = state.db.list_schedules(server.id).await?;
    let mut data = Vec::with_capacity(schedules.len());
    for schedule in &schedules {
        let tasks = state.db.list_tasks(schedule.id).await?;
        data.push(schedule_json(schedule, &tasks));
    }
    Ok(Json(json!({ "object": "list", "data": data })))
}

/// GET /api/client/servers/{server}/schedules/{schedule}
pub async fn schedule_view(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path((identifier, schedule_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "schedule.read").await?;
    let id: u32 = schedule_id
        .parse()
        .map_err(|_| ApiError::not_found("The requested schedule could not be found."))?;
    let schedule = state
        .db
        .get_schedule(server.id, id)
        .await?
        .ok_or_else(|| ApiError::not_found("The requested schedule could not be found."))?;
    let tasks = state.db.list_tasks(schedule.id).await?;
    Ok(Json(schedule_json(&schedule, &tasks)))
}

/// POST /api/client/servers/{server}/schedules  (create)
pub async fn schedule_store(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "schedule.create").await?;
    let body = json_object(payload)?;
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let minute = body.get("minute").and_then(|v| v.as_str()).unwrap_or("*").to_string();
    let hour = body.get("hour").and_then(|v| v.as_str()).unwrap_or("*").to_string();
    let day_of_month = body.get("day_of_month").and_then(|v| v.as_str()).unwrap_or("*").to_string();
    let month = body.get("month").and_then(|v| v.as_str()).unwrap_or("*").to_string();
    let day_of_week = body.get("day_of_week").and_then(|v| v.as_str()).unwrap_or("*").to_string();
    let is_active = body.get("is_active").and_then(|v| v.as_bool()).unwrap_or(false);
    let only_when_online = body.get("only_when_online").and_then(|v| v.as_bool()).unwrap_or(false);
    if name.trim().is_empty() {
        return Err(ApiError::validation("The name field is required."));
    }
    // validate cron
    crate::cron_util::next_run(&minute, &hour, &day_of_month, &month, &day_of_week)
        .map_err(|_| ApiError::validation("The cron data provided does not evaluate to a valid expression."))?;
    let schedule = state.db.create_schedule(server.id, &name, &minute, &hour, &day_of_month, &month, &day_of_week, is_active, only_when_online).await?;
    let tasks = state.db.list_tasks(schedule.id).await?;
    Ok(Json(schedule_json(&schedule, &tasks)))
}

/// POST /api/client/servers/{server}/schedules/{schedule} (update)
pub async fn schedule_update(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path((identifier, schedule_id)): Path<(String, String)>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "schedule.update").await?;
    let id: u32 = schedule_id.parse().map_err(|_| ApiError::not_found("The requested schedule could not be found."))?;
    let existing = state.db.get_schedule(server.id, id).await?.ok_or_else(|| ApiError::not_found("The requested schedule could not be found."))?;
    let body = json_object(payload)?;
    let name = body.get("name").and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or(existing.name.clone());
    let minute = body.get("minute").and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or(existing.cron_minute.clone());
    let hour = body.get("hour").and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or(existing.cron_hour.clone());
    let day_of_month = body.get("day_of_month").and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or(existing.cron_day_of_month.clone());
    let month = body.get("month").and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or(existing.cron_month.clone());
    let day_of_week = body.get("day_of_week").and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or(existing.cron_day_of_week.clone());
    let is_active = body.get("is_active").and_then(|v| v.as_bool()).unwrap_or(existing.is_active);
    let only_when_online = body.get("only_when_online").and_then(|v| v.as_bool()).unwrap_or(existing.only_when_online);
    crate::cron_util::next_run(&minute, &hour, &day_of_month, &month, &day_of_week)
        .map_err(|_| ApiError::validation("The cron data provided does not evaluate to a valid expression."))?;
    let schedule = state.db.update_schedule(id, server.id, &name, &minute, &hour, &day_of_month, &month, &day_of_week, is_active, only_when_online).await?;
    let tasks = state.db.list_tasks(schedule.id).await?;
    Ok(Json(schedule_json(&schedule, &tasks)))
}

/// POST /api/client/servers/{server}/schedules/{schedule}/execute
pub async fn schedule_execute(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path((identifier, schedule_id)): Path<(String, String)>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "schedule.update").await?;
    let id: u32 = schedule_id.parse().map_err(|_| ApiError::not_found("The requested schedule could not be found."))?;
    let _ = state.db.get_schedule(server.id, id).await?.ok_or_else(|| ApiError::not_found("The requested schedule could not be found."))?;
    // Queueing execution is a Wings/queue concern; mark accepted.
    Ok((StatusCode::ACCEPTED, Json(json!([]))))
}

/// DELETE /api/client/servers/{server}/schedules/{schedule}
pub async fn schedule_delete(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path((identifier, schedule_id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "schedule.delete").await?;
    let id: u32 = schedule_id.parse().map_err(|_| ApiError::not_found("The requested schedule could not be found."))?;
    state.db.delete_schedule(id, server.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// POST /api/client/servers/{server}/schedules/{schedule}/tasks
pub async fn task_store(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path((identifier, schedule_id)): Path<(String, String)>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "schedule.update").await?;
    let sid: u32 = schedule_id.parse().map_err(|_| ApiError::not_found("The requested schedule could not be found."))?;
    let schedule = state.db.get_schedule(server.id, sid).await?.ok_or_else(|| ApiError::not_found("The requested schedule could not be found."))?;
    let body = json_object(payload)?;
    let action = body.get("action").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if action.is_empty() { return Err(ApiError::validation("The action field is required.")); }
    let payload_str = body.get("payload").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let time_offset = body.get("time_offset").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    let continue_on_failure = body.get("continue_on_failure").and_then(|v| v.as_bool()).unwrap_or(false);
    let requested_seq = body.get("sequence_id").and_then(|v| v.as_u64()).map(|v| v as u32);
    // compute next sequence
    let tasks = state.db.list_tasks(schedule.id).await?;
    let max_seq = tasks.iter().map(|t| t.sequence_id).max().unwrap_or(0);
    let sequence_id = requested_seq.unwrap_or(max_seq + 1);
    let task = state.db.create_task(schedule.id, sequence_id, &action, &payload_str, time_offset, continue_on_failure).await?;
    Ok(Json(task_json(&task)))
}

/// POST /api/client/servers/{server}/schedules/{schedule}/tasks/{task}
pub async fn task_update(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path((identifier, schedule_id, task_id)): Path<(String, String, String)>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "schedule.update").await?;
    let sid: u32 = schedule_id.parse().map_err(|_| ApiError::not_found("The requested schedule could not be found."))?;
    let tid: u32 = task_id.parse().map_err(|_| ApiError::not_found("The requested task could not be found."))?;
    let schedule = state.db.get_schedule(server.id, sid).await?.ok_or_else(|| ApiError::not_found("The requested schedule could not be found."))?;
    let _task = state.db.list_tasks(schedule.id).await?.into_iter().find(|t| t.id == tid).ok_or_else(|| ApiError::not_found("The requested task could not be found."))?;
    let body = json_object(payload)?;
    let action = body.get("action").and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or(_task.action.clone());
    let payload_str = body.get("payload").and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or(_task.payload.clone());
    let time_offset = body.get("time_offset").and_then(|v| v.as_u64()).map(|v| v as u32).unwrap_or(_task.time_offset);
    let continue_on_failure = body.get("continue_on_failure").and_then(|v| v.as_bool()).unwrap_or(_task.continue_on_failure);
    let sequence_id = body.get("sequence_id").and_then(|v| v.as_u64()).map(|v| v as u32).unwrap_or(_task.sequence_id);
    let task = state.db.update_task(tid, schedule.id, sequence_id, &action, &payload_str, time_offset, continue_on_failure).await?;
    Ok(Json(task_json(&task)))
}

/// DELETE /api/client/servers/{server}/schedules/{schedule}/tasks/{task}
pub async fn task_delete(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path((identifier, schedule_id, task_id)): Path<(String, String, String)>,
) -> ApiResult<StatusCode> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "schedule.update").await?;
    let sid: u32 = schedule_id.parse().map_err(|_| ApiError::not_found("The requested schedule could not be found."))?;
    let tid: u32 = task_id.parse().map_err(|_| ApiError::not_found("The requested task could not be found."))?;
    state.db.delete_task(tid, sid).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// POST /api/client/servers/{server}/network/allocations/{allocation} (update notes)
pub async fn network_allocation_update(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path((identifier, allocation_id)): Path<(String, String)>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "allocation.update").await?;
    let aid: u32 = allocation_id.parse().map_err(|_| ApiError::not_found("The requested allocation could not be found."))?;
    let allocations = state.db.list_allocations(server.id).await?;
    let allocation = allocations.into_iter().find(|a| a.id == aid).ok_or_else(|| ApiError::not_found("The requested allocation could not be found."))?;
    let body = json_object(payload).unwrap_or_default();
    let notes = body.get("notes").and_then(|v| v.as_str()).map(|s| s.to_string());
    state.db.update_allocation_notes(aid, server.id, notes.as_deref()).await?;
    let mut updated = allocation;
    updated.notes = notes;
    Ok(Json(allocation_client_json(&updated, updated.id == server.allocation_id)))
}

/// POST /api/client/servers/{server}/network/allocations/{allocation}/primary
pub async fn network_allocation_primary(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path((identifier, allocation_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "allocation.update").await?;
    let aid: u32 = allocation_id.parse().map_err(|_| ApiError::not_found("The requested allocation could not be found."))?;
    let allocations = state.db.list_allocations(server.id).await?;
    let allocation = allocations.into_iter().find(|a| a.id == aid).ok_or_else(|| ApiError::not_found("The requested allocation could not be found."))?;
    state.db.set_primary_allocation(server.id, aid).await?;
    Ok(Json(allocation_client_json(&allocation, true)))
}

/// DELETE /api/client/servers/{server}/network/allocations/{allocation}
pub async fn network_allocation_delete(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path((identifier, allocation_id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "allocation.delete").await?;
    let aid: u32 = allocation_id.parse().map_err(|_| ApiError::not_found("The requested allocation could not be found."))?;
    if aid == server.allocation_id {
        return Err(ApiError::validation("You cannot delete the primary allocation for this server."));
    }
    state.db.unassign_allocation(server.id, aid).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// POST /api/client/servers/{server}/users (create subuser)
pub async fn subuser_store(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "user.create").await?;
    let body = json_object(payload)?;
    let email = body.get("email").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if email.is_empty() { return Err(ApiError::validation("The email field is required.")); }
    let permissions: Vec<String> = body.get("permissions").and_then(|v| v.as_array()).map(|arr| arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
    let user = match state.db.get_user_by_email(&email).await? {
        Some(user) => user,
        None => {
            let local = email.split('@').next().unwrap_or("user");
            let username = format!("{}{}", local.chars().take(60).collect::<String>(), rand::random::<u16>());
            let hash = bcrypt::hash("password", state.config.bcrypt_rounds).map_err(ApiError::internal)?;
            let input = crate::db::users::NewUser {
                external_id: None,
                username,
                email: email.clone(),
                name_first: Some("Server".into()),
                name_last: Some("Subuser".into()),
                password_hash: hash,
                language: "en".into(),
                root_admin: false,
            };
            state.db.create_user(&input).await?
        }
    };
    if user.id == server.owner_id {
        return Err(ApiError::validation("The user is the server owner."));
    }
    let existing = state.db.list_subusers(server.id).await?;
    if existing.iter().any(|s| s.user.id == user.id) {
        return Err(ApiError::validation("A user with that email address is already assigned as a subuser for this server."));
    }
    state.db.create_subuser(server.id, user.id, &permissions).await?;
    let subusers = state.db.list_subusers(server.id).await?;
    let subuser = subusers.into_iter().find(|s| s.user.id == user.id).ok_or_else(|| ApiError::internal("subuser not found"))?;
    Ok(Json(client_subuser_json(&subuser.user, &subuser.permissions)))
}

/// POST /api/client/servers/{server}/users/{user} (update permissions)
pub async fn subuser_update(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path((identifier, user_id)): Path<(String, String)>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "user.update").await?;
    let uid: u32 = user_id.parse().map_err(|_| ApiError::not_found("The requested subuser could not be found."))?;
    let body = json_object(payload)?;
    let permissions: Vec<String> = body.get("permissions").and_then(|v| v.as_array()).map(|arr| arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
    state.db.update_subuser(server.id, uid, &permissions).await?;
    let subusers = state.db.list_subusers(server.id).await?;
    let subuser = subusers.into_iter().find(|s| s.user.id == uid).ok_or_else(|| ApiError::not_found("The requested subuser could not be found."))?;
    Ok(Json(client_subuser_json(&subuser.user, &subuser.permissions)))
}

/// DELETE /api/client/servers/{server}/users/{user}
pub async fn subuser_delete(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path((identifier, user_id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "user.delete").await?;
    let uid: u32 = user_id.parse().map_err(|_| ApiError::not_found("The requested subuser could not be found."))?;
    state.db.delete_subuser(server.id, uid).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// PUT /api/client/servers/{server}/startup/variable
pub async fn startup_variable_update(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "startup.update").await?;
    let body = json_object(payload)?;
    let key = body.get("key").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let value = body.get("value").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if key.is_empty() { return Err(ApiError::validation("The key field is required.")); }
    let variables = state.db.list_egg_variables(&server, false).await?;
    let variable = variables.into_iter().find(|v| v.env_variable == key).ok_or_else(|| ApiError::bad_request("The environment variable you are trying to edit does not exist."))?;
    if !variable.user_viewable { return Err(ApiError::bad_request("The environment variable you are trying to edit does not exist.")); }
    if !variable.user_editable { return Err(ApiError::bad_request("The environment variable you are trying to edit is read-only.")); }
    state.db.update_server_variable(server.id, variable.id, &value).await?;
    let mut variable = variable;
    variable.server_value = Some(value);
    let allocations = state.db.list_allocations(server.id).await?;
    let rendered = startup_command(&server, &allocations, &state.db.list_egg_variables(&server, false).await?, false);
    Ok(Json(json!({
        "object": "egg_variable",
        "attributes": {
            "name": variable.name,
            "description": variable.description,
            "env_variable": variable.env_variable,
            "default_value": variable.default_value,
            "server_value": variable.server_value,
            "is_editable": variable.user_editable,
            "rules": variable.rules,
        },
        "meta": {
            "startup_command": rendered,
            "raw_startup_command": server.startup,
        }
    })))
}

/// POST /api/client/servers/{server}/settings/rename
pub async fn settings_rename(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<StatusCode> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "settings.rename").await?;
    let body = json_object(payload)?;
    let mut server = server;
    if let Some(name) = body.get("name").and_then(|v| v.as_str()) { server.name = name.to_string(); }
    if let Some(desc) = body.get("description").and_then(|v| v.as_str()) { server.description = desc.to_string(); }
    state.db.save_server(&server).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// POST /api/client/servers/{server}/settings/reinstall
pub async fn settings_reinstall(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
) -> ApiResult<StatusCode> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "settings.reinstall").await?;
    // call Wings reinstall
    let node_token = crate::crypto::decrypt_laravel(&server.node_daemon_token, &state.config.app_key).map_err(|e| ApiError::internal(format!("node token decrypt failed: {e}")))?;
    let url = format!("{}://{}:{}/api/servers/{}/reinstall", server.node_scheme, server.node_fqdn, server.node_listen, server.uuid);
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(10)).build().map_err(ApiError::internal)?;
    let _ = client.post(&url).bearer_auth(format!("{}.{}", server.node_daemon_token_id, node_token)).send().await;
    Ok(StatusCode::ACCEPTED)
}

/// PUT /api/client/servers/{server}/settings/docker-image
pub async fn settings_docker_image(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<StatusCode> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "startup.docker-image").await?;
    let body = json_object(payload)?;
    let image = body.get("docker_image").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if image.is_empty() { return Err(ApiError::validation("The docker_image field is required.")); }
    let egg = state.db.get_egg(server.egg_id).await?.ok_or_else(|| ApiError::internal("server egg is missing"))?;
    let images: Vec<String> = egg.docker_images.as_deref().and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok()).and_then(|v| v.as_object().map(|o| o.values().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())).unwrap_or_default();
    if !images.contains(&image) {
        // manually set check: if current image not in allowed list, reject
        if !images.contains(&server.image) {
            return Err(ApiError::bad_request("This server's Docker image has been manually set by an administrator and cannot be updated."));
        }
    }
    let mut server = server;
    server.image = image;
    state.db.save_server(&server).await?;
    Ok(StatusCode::NO_CONTENT)
}
