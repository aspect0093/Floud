use crate::crypto;
use crate::error::{ApiError, ApiResult};
use crate::models::ServerRow;
use crate::state::AppState;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use crate::api::handlers::json_object;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Json;
use chrono::Utc;
use serde_json::{json, Value};
use std::collections::HashMap;

async fn remote_node(state: &AppState, headers: &HeaderMap) -> Result<crate::models::NodeRow, ApiError> {
    let bearer = headers.get("authorization").and_then(|v| v.to_str().ok()).and_then(|s| s.strip_prefix("Bearer ")).or_else(|| headers.get("authorization").and_then(|v| v.to_str().ok()).and_then(|s| s.strip_prefix("bearer "))).ok_or_else(|| ApiError::forbidden("Access to this endpoint must include an Authorization header."))?;
    let parts: Vec<&str> = bearer.split('.').collect();
    if parts.len() != 2 || parts[0].is_empty() || parts[1].is_empty() {
        return Err(ApiError::validation("The Authorization header provided was not in a valid format."));
    }
    let node = state.db.get_node_by_token_id(parts[0]).await?.ok_or_else(|| ApiError::forbidden("You are not authorized to access this resource."))?;
    let token = crypto::decrypt_laravel(&node.daemon_token, &state.config.app_key).map_err(|_| ApiError::forbidden("You are not authorized to access this resource."))?;
    if !crypto::constant_time_eq(token.as_bytes(), parts[1].as_bytes()) {
        return Err(ApiError::forbidden("You are not authorized to access this resource."));
    }
    Ok(node)
}

fn server_config(server: &ServerRow, allocations: &[crate::models::AllocationRow], variables: &[crate::models::EggVariableRow]) -> Value {
    let primary = allocations.iter().find(|a| a.id == server.allocation_id).cloned().or_else(|| allocations.first().cloned());
    let mut env = HashMap::new();
    for v in variables {
        env.insert(v.env_variable.clone(), v.server_value.clone().unwrap_or_else(|| v.default_value.clone()));
    }
    env.insert("STARTUP".to_string(), server.startup.clone());
    env.insert("P_SERVER_UUID".to_string(), server.uuid.clone());
    // location short unknown; leave
    let alloc_mappings: Value = json!({});
    let mounts: Vec<Value> = vec![];
    json!({
        "settings": {
            "uuid": server.uuid,
            "meta": {"name": server.name, "description": server.description},
            "suspended": server.status.as_deref() == Some("suspended"),
            "environment": env,
            "invocation": server.startup,
            "skip_egg_scripts": server.skip_scripts,
            "build": {
                "memory_limit": server.memory,
                "swap": server.swap,
                "io_weight": server.io,
                "cpu_limit": server.cpu,
                "threads": server.threads,
                "disk_space": server.disk,
                "oom_disabled": server.oom_disabled,
            },
            "container": {"image": server.image, "requires_rebuild": false},
            "allocations": {
                "force_outgoing_ip": false,
                "default": {
                    "ip": primary.as_ref().map(|a| a.ip.clone()).unwrap_or_default(),
                    "port": primary.as_ref().map(|a| a.port).unwrap_or(0),
                },
                "mappings": alloc_mappings,
            },
            "mounts": mounts,
            "egg": {"id": server.egg_id.to_string(), "file_denylist": []},
        },
        "process_configuration": {}
    })
}

pub async fn sftp_auth(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::extract::Form(form): axum::extract::Form<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let node = remote_node(&state, &headers).await?;
    let username = form.get("username").cloned().unwrap_or_default();
    let password = form.get("password").cloned().unwrap_or_default();
    let r#type = form.get("type").cloned().unwrap_or_default();
    // parse username: server.uuid at end after last dot (reversed in Laravel)
    let chars: Vec<char> = username.chars().rev().collect();
    // split into 2 parts by first dot in reversed
    let (server_part, user_part) = if let Some(pos) = chars.iter().position(|c| *c == '.') {
        (chars[..pos].iter().rev().collect::<String>(), chars[pos+1..].iter().rev().collect::<String>())
    } else {
        (username.clone(), String::new())
    };
    let server = state.db.get_server_by_identifier(&server_part).await?.ok_or_else(|| ApiError::forbidden("Authorization credentials were not correct, please try again."))?;
    if server.node_id != node.id {
        return Err(ApiError::forbidden("Authorization credentials were not correct, please try again."));
    }
    let user = state.db.get_user_by_login(&user_part).await?.ok_or_else(|| ApiError::forbidden("Authorization credentials were not correct, please try again."))?;
    if r#type != "public_key" {
        if !bcrypt::verify(&password, &user.password).unwrap_or(false) {
            return Err(ApiError::forbidden("Authorization credentials were not correct, please try again."));
        }
    } else {
        let fp = ssh_fingerprint(&password);
        let keys = state.db.list_ssh_keys(user.id).await?;
        if !keys.iter().any(|k| k.fingerprint == fp) {
            return Err(ApiError::forbidden("Authorization credentials were not correct, please try again."));
        }
    }
    // validate sftp access
    if !user.root_admin && user.id != server.owner_id {
        let subs = state.db.list_subusers(server.id).await?;
        let perms = subs.iter().find(|s| s.user.id == user.id).map(|s| s.permissions.clone()).unwrap_or_default();
        if !perms.iter().any(|p| p == "file.sftp" || p == "*") {
            return Err(ApiError::forbidden("You do not have permission to access SFTP for this server."));
        }
    }
    if server.status.as_deref() == Some("suspended") || node.maintenance_mode { return Err(ApiError::forbidden("Server is not accessible.")); }
    let perms = if user.root_admin || user.id == server.owner_id { json!(["*"]) } else {
        let subs = state.db.list_subusers(server.id).await?;
        let p = subs.iter().find(|s| s.user.id == user.id).map(|s| s.permissions.clone()).unwrap_or_default();
        json!(p)
    };
    Ok(Json(json!({"user": user.uuid, "server": server.uuid, "permissions": perms})))
}

pub async fn servers_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let node = remote_node(&state, &headers).await?;
    let per_page: usize = params.get("per_page").and_then(|v| v.parse().ok()).unwrap_or(50);
    let servers = list_servers_by_node(&state, node.id).await?;
    let page: usize = params.get("page").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
    let total = servers.len();
    let start = (page-1)*per_page;
    let slice = if start < total { &servers[start..(start+per_page).min(total)] } else { &[] };
    let mut data = Vec::new();
    for server in slice {
        let allocations = state.db.list_allocations(server.id).await?;
        let variables = state.db.list_egg_variables(server, false).await?;
        let cfg = server_config(server, &allocations, &variables);
        data.push(json!({"settings": cfg.get("settings").cloned().unwrap_or(json!({})), "process_configuration": {}}));
    }
    Ok(Json(json!({"object":"list","data": data})))
}

pub async fn server_details(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(uuid): Path<String>,
) -> ApiResult<Json<Value>> {
    let node = remote_node(&state, &headers).await?;
    let server = state.db.get_server_by_identifier(&uuid).await?.ok_or_else(|| ApiError::not_found("Not found"))?;
    if server.node_id != node.id {
        return Err(ApiError::forbidden("Not authorized"));
    }
    let allocations = state.db.list_allocations(server.id).await?;
    let variables = state.db.list_egg_variables(&server, false).await?;
    let cfg = server_config(&server, &allocations, &variables);
    Ok(Json(cfg))
}

pub async fn reset_state(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    let node = remote_node(&state, &headers).await?;
    // Load restoring servers.
    let restoring = state.db.list_restoring_servers_by_node(node.id).await?;
    if !restoring.is_empty() {
        let server_ids: Vec<u32> = restoring.iter().map(|s| s.id).collect();
        let backups = state.db.list_backups_for_servers(&server_ids).await?;
        // map server_id -> backup (last by id)
        let mut backup_map: std::collections::HashMap<u32, crate::models::BackupRow> = std::collections::HashMap::new();
        for b in backups {
            backup_map.insert(b.server_id, b);
        }
        for server in &restoring {
            if let Some(backup) = backup_map.get(&server.id) {
                let props = json!({"name": backup.name});
                let props_str = serde_json::to_string(&props).unwrap();
                let log_id = state.db.create_activity_log("server:backup.restore-failed", "127.0.0.1", &props_str, Utc::now(), None, None).await?;
                state.db.create_activity_subject(log_id, "Pterodactyl\\Models\\Server", server.id as i64).await?;
                state.db.create_activity_subject(log_id, "Pterodactyl\\Models\\Backup", backup.id).await?;
            }
        }
    }
    // reset installing/restoring statuses for servers on node
    state.db.reset_server_states(node.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_servers_by_node(state: &AppState, node_id: u32) -> Result<Vec<ServerRow>, ApiError> {
    // SQL/Mongo: add method? Use direct filtering via db? We'll add helper method.
    state.db.list_servers_by_node(node_id).await.map_err(ApiError::from)
}

fn ssh_fingerprint(public_key: &str) -> String {
    let trimmed = public_key.trim();
    // if key has spaces, take second token
    let blob_b64 = trimmed.split_whitespace().nth(1).unwrap_or(trimmed);
    use base64::Engine;
    if let Ok(blob) = base64::engine::general_purpose::STANDARD.decode(blob_b64) {
        let hash = crypto::sha256_bytes(&blob);
        format!("SHA256:{}", base64::engine::general_purpose::STANDARD.encode(hash))
    } else {
        crypto::sha256_hex(trimmed)
    }
}

fn parse_bool(value: Option<&Value>) -> Option<bool> {
    match value {
        Some(Value::Bool(b)) => Some(*b),
        Some(Value::Number(n)) => {
            if n.as_i64() == Some(1) { Some(true) }
            else if n.as_i64() == Some(0) { Some(false) }
            else { None }
        }
        Some(Value::String(s)) => match s.trim().to_lowercase().as_str() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn verror(source: &str, rule: &str, detail: &str) -> Value {
    json!({
        "code": "ValidationException",
        "status": "422",
        "detail": detail,
        "meta": {"source_field": source, "rule": rule}
    })
}

fn is_uuid(value: &str) -> bool {
    // Basic UUID check.
    value.len() == 36 && value.chars().filter(|c| *c == '-').count() == 4
}

fn is_ip(value: &str) -> bool {
    value.parse::<std::net::IpAddr>().is_ok()
}

pub async fn install_index(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(uuid): Path<String>,
) -> ApiResult<Json<Value>> {
    let node = remote_node(&state, &headers).await?;
    let server = state.db.get_server_by_identifier(&uuid).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    if server.node_id != node.id {
        return Err(ApiError::forbidden("Requesting node does not have permission to access this server."));
    }
    let egg = state.db.get_egg(server.egg_id).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    let (container, entry, script) = if let Some(from) = egg.copy_script_from {
        if let Some(other) = state.db.get_egg(from).await? {
            (other.script_container, other.script_entry, other.script_install)
        } else {
            (egg.script_container, egg.script_entry, egg.script_install)
        }
    } else {
        (egg.script_container, egg.script_entry, egg.script_install)
    };
    Ok(Json(json!({
        "container_image": container,
        "entrypoint": entry,
        "script": script,
    })))
}

pub async fn install_store(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(uuid): Path<String>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<StatusCode> {
    let node = remote_node(&state, &headers).await?;
    let body = json_object(payload)?;
    let successful_raw = body.get("successful").cloned();
    let reinstall_raw = body.get("reinstall").cloned();

    let mut errors = Vec::new();
    let successful = match &successful_raw {
        None => {
            errors.push(verror("successful", "present", "The successful field is required."));
            None
        }
        Some(v) => match parse_bool(Some(v)) {
            Some(b) => Some(b),
            None => {
                errors.push(verror("successful", "boolean", "The successful field must be true or false."));
                None
            }
        },
    };
    let reinstall = match &reinstall_raw {
        None => Some(false),
        Some(v) => match parse_bool(Some(v)) {
            Some(b) => Some(b),
            None => {
                errors.push(verror("reinstall", "boolean", "The reinstall field must be true or false."));
                None
            }
        },
    };

    if !errors.is_empty() {
        return Err(ApiError::validation_errors(errors));
    }
    let successful = successful.unwrap_or(false);
    let reinstall = reinstall.unwrap_or(false);

    let server = state.db.get_server_by_identifier(&uuid).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    if server.node_id != node.id {
        return Err(ApiError::forbidden("Requesting node does not have permission to access this server."));
    }

    let was_suspended = server.status.as_deref() == Some("suspended");
    let mut server = server;
    let status = if successful {
        None
    } else if reinstall {
        Some("reinstall_failed".to_string())
    } else {
        Some("install_failed".to_string())
    };
    server.status = if was_suspended { Some("suspended".to_string()) } else { status };
    server.installed_at = Some(Utc::now());
    state.db.save_server(&server).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn activity(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<StatusCode> {
    let node = remote_node(&state, &headers).await?;
    let body = json_object(payload)?;

    let data = match body.get("data") {
        Some(Value::Array(arr)) => arr.clone(),
        _ => {
            return Err(ApiError::validation_errors(vec![verror("data", "required", "The data field is required.")]));
        }
    };

    // Validate each event.
    let mut errors = Vec::new();
    for (i, event) in data.iter().enumerate() {
        let obj = match event.as_object() {
            Some(o) => o,
            None => {
                errors.push(verror(&format!("data.{}", i), "array", "The event must be an object."));
                continue;
            }
        };
        // user sometimes nullable uuid
        if let Some(user) = obj.get("user") {
            if !user.is_null() {
                let s = user.as_str().unwrap_or("");
                if s.is_empty() || !is_uuid(s) {
                    errors.push(verror(&format!("data.{}.user", i), "uuid", "The user must be a valid UUID."));
                }
            }
        }
        // server required uuid
        match obj.get("server").and_then(|v| v.as_str()) {
            Some(s) if is_uuid(s) => {}
            _ => errors.push(verror(&format!("data.{}.server", i), "required", "The server field is required.")),
        }
        // event required string
        match obj.get("event").and_then(|v| v.as_str()) {
            Some(_) => {}
            _ => errors.push(verror(&format!("data.{}.event", i), "required", "The event field is required.")),
        }
        // metadata present nullable array
        match obj.get("metadata") {
            None => errors.push(verror(&format!("data.{}.metadata", i), "present", "The metadata field is required.")),
            Some(Value::Null) => {}
            Some(Value::Array(_)) => {}
            Some(_) => errors.push(verror(&format!("data.{}.metadata", i), "array", "The metadata must be an array.")),
        }
        // ip sometimes nullable ip
        if let Some(ip) = obj.get("ip") {
            if !ip.is_null() {
                let s = ip.as_str().unwrap_or("");
                if s.is_empty() || !is_ip(s) {
                    errors.push(verror(&format!("data.{}.ip", i), "ip", "The ip must be a valid IP address."));
                }
            }
        }
        // timestamp required string
        match obj.get("timestamp").and_then(|v| v.as_str()) {
            Some(_) => {}
            _ => errors.push(verror(&format!("data.{}.timestamp", i), "required", "The timestamp field is required.")),
        }
    }

    if !errors.is_empty() {
        return Err(ApiError::validation_errors(errors));
    }

    // Ingest.
    let servers_on_node = state.db.list_servers_by_node(node.id).await?;
    let server_map: std::collections::HashMap<String, crate::models::ServerRow> =
        servers_on_node.into_iter().map(|s| (s.uuid.clone(), s)).collect();

    for event in &data {
        let obj = event.as_object().unwrap();
        let server_uuid = obj.get("server").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let event_name = obj.get("event").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if !event_name.starts_with("server:") {
            continue;
        }
        let server = match server_map.get(&server_uuid) {
            Some(s) => s.clone(),
            None => continue,
        };

        let user_uuid = obj.get("user").and_then(|v| v.as_str()).map(|s| s.to_string());
        let user_row = if let Some(uu) = &user_uuid {
            let filters = crate::db::users::UserFilters {
                email: None,
                uuid: Some(uu.clone()),
                username: None,
                external_id: None,
                sort: "id".to_string(),
                page: 1,
                per_page: 1,
            };
            let (users, _) = state.db.list_users(&filters).await?;
            users.into_iter().next()
        } else {
            None
        };

        let timestamp_raw = obj.get("timestamp").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let (when, original_ts) = match chrono::DateTime::parse_from_rfc3339(&timestamp_raw) {
            Ok(dt) => (dt.with_timezone(&Utc), None),
            Err(_) => {
                // try with millis
                match chrono::DateTime::parse_from_rfc3339(&timestamp_raw) {
                    Ok(dt) => (dt.with_timezone(&Utc), None),
                    Err(_) => (Utc::now(), Some(timestamp_raw.clone())),
                }
            }
        };
        // Actually use regex trim millis? Laravel uses RFC3339. We'll parse loosely.
        let metadata = obj.get("metadata").cloned().unwrap_or(json!({}));
        let mut props = metadata;
        if original_ts.is_some() {
            if let Some(m) = props.as_object_mut() {
                m.insert("original_timestamp".to_string(), json!(timestamp_raw));
            }
        }
        let props_str = serde_json::to_string(&props).unwrap_or_else(|_| "{}".to_string());

        let ip = obj.get("ip").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("127.0.0.1").to_string();

        let actor_id = user_row.as_ref().map(|u| u.id);
        let actor_type = user_row.as_ref().map(|_| "Pterodactyl\\Models\\User".to_string());

        let log_id = state.db.create_activity_log(&event_name, &ip, &props_str, when, actor_id, actor_type.as_deref()).await?;
        state.db.create_activity_subject(log_id, "Pterodactyl\\Models\\Server", server.id as i64).await?;
    }

    Ok(StatusCode::NO_CONTENT)
}

pub async fn transfer_failure(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(uuid): Path<String>,
) -> ApiResult<StatusCode> {
    let node = remote_node(&state, &headers).await?;
    let server = state.db.get_server_by_identifier(&uuid).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    let transfer = state.db.get_active_transfer(server.id).await?.ok_or_else(|| ApiError::conflict("Server is not being transferred."))?;
    if node.id != transfer.old_node && node.id != transfer.new_node {
        return Err(ApiError::forbidden("Requesting node does not have permission to access this server."));
    }
    let mut transfer = transfer;
    transfer.successful = Some(false);
    state.db.save_transfer(&transfer).await?;
    // unassign new allocations
    let mut ids = vec![transfer.new_allocation];
    if let Some(s) = &transfer.new_additional_allocations {
        if let Ok(v) = serde_json::from_str::<Vec<u32>>(s) { ids.extend(v); }
        else if let Ok(v) = serde_json::from_str::<Vec<i64>>(s) { ids.extend(v.into_iter().map(|x| x as u32)); }
    }
    state.db.unassign_allocations(&ids).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn transfer_success(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(uuid): Path<String>,
) -> ApiResult<StatusCode> {
    let node = remote_node(&state, &headers).await?;
    let server = state.db.get_server_by_identifier(&uuid).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    let transfer = state.db.get_active_transfer(server.id).await?.ok_or_else(|| ApiError::conflict("Server is not being transferred."))?;
    if node.id != transfer.new_node {
        return Err(ApiError::forbidden("Requesting node does not have permission to access this server."));
    }
    // complete transfer
    let mut transfer = transfer;
    // unassign old allocations
    let mut old_ids = vec![transfer.old_allocation];
    if let Some(s) = &transfer.old_additional_allocations {
        if let Ok(v) = serde_json::from_str::<Vec<u32>>(s) { old_ids.extend(v); }
        else if let Ok(v) = serde_json::from_str::<Vec<i64>>(s) { old_ids.extend(v.into_iter().map(|x| x as u32)); }
    }
    state.db.unassign_allocations(&old_ids).await?;

    // update server
    let mut server = server;
    server.allocation_id = transfer.new_allocation;
    server.node_id = transfer.new_node;
    state.db.save_server(&server).await?;

    transfer.successful = Some(true);
    state.db.save_transfer(&transfer).await?;

    // HTTP delete to old node
    let old_node = state.db.get_node(transfer.old_node).await?;
    if let Some(old_node) = old_node {
        let token = crypto::decrypt_laravel(&old_node.daemon_token, &state.config.app_key).unwrap_or_default();
        let url = format!("{}://{}:{}/api/servers/{}", old_node.scheme, old_node.fqdn, old_node.daemon_listen, server.uuid);
        let client = reqwest::Client::new();
        let _ = client.delete(&url).header("Authorization", format!("Bearer {}", token)).send().await;
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn backup_upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(backup): Path<String>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let node = remote_node(&state, &headers).await?;
    let _size: i64 = params.get("size").and_then(|v| v.parse().ok()).unwrap_or(0);
    if _size <= 0 {
        return Err(ApiError::bad_request("A non-empty \"size\" query parameter must be provided."));
    }
    let model = state.db.get_backup_by_uuid(&backup).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    let server = state.db.get_server_by_id(model.server_id).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    if server.node_id != node.id {
        return Err(ApiError::forbidden("Requesting node does not have permission to access this server."));
    }
    if model.completed_at.is_some() {
        return Err(ApiError::conflict("This backup is already in a completed state."));
    }
    // No S3 adapter configured by default.
    Err(ApiError::bad_request("The configured backup adapter is not an S3 compatible adapter."))
}

pub async fn backup_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(backup): Path<String>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<StatusCode> {
    let node = remote_node(&state, &headers).await?;
    let body = json_object(payload)?;
    let model = state.db.get_backup_by_uuid(&backup).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    let server = state.db.get_server_by_id(model.server_id).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    if server.node_id != node.id {
        return Err(ApiError::forbidden("Requesting node does not have permission to access this server."));
    }
    if model.is_successful {
        return Err(ApiError::bad_request("Cannot update the status of a backup that is already marked as completed."));
    }

    // Validate
    let successful_raw = body.get("successful").cloned();
    let checksum_raw = body.get("checksum").cloned();
    let checksum_type_raw = body.get("checksum_type").cloned();
    let size_raw = body.get("size").cloned();
    let parts_raw = body.get("parts").cloned();

    let mut errors = Vec::new();
    let successful = match &successful_raw {
        None => { errors.push(verror("successful", "required", "The successful field is required.")); None }
        Some(v) => match parse_bool(Some(v)) {
            Some(b) => Some(b),
            None => { errors.push(verror("successful", "boolean", "The successful field must be true or false.")); None }
        }
    };
    let successful = successful.unwrap_or(false);

    // checksum required_if successful
    let checksum = checksum_raw.as_ref().and_then(|v| v.as_str()).map(|s| s.to_string());
    let checksum_type = checksum_type_raw.as_ref().and_then(|v| v.as_str()).map(|s| s.to_string());
    let size = size_raw.as_ref().and_then(|v| v.as_i64());

    if successful {
        if checksum.is_none() { errors.push(verror("checksum", "required_if", "The checksum field is required when successful is true.")); }
        if checksum_type.is_none() { errors.push(verror("checksum_type", "required_if", "The checksum_type field is required when successful is true.")); }
        if size.is_none() { errors.push(verror("size", "required_if", "The size field is required when successful is true.")); }
    }
    // parts validation
    let parts = parts_raw.clone();
    if let Some(Value::Array(arr)) = &parts {
        for (i, p) in arr.iter().enumerate() {
            let obj = p.as_object();
            let etag = obj.and_then(|o| o.get("etag")).and_then(|v| v.as_str());
            let part_number = obj.and_then(|o| o.get("part_number")).and_then(|v| v.as_i64());
            if etag.is_none() {
                // required string; only if parts present? Laravel required string
                errors.push(verror(&format!("parts.{}.etag", i), "required", "The etag field is required."));
            }
            if part_number.is_none() {
                errors.push(verror(&format!("parts.{}.part_number", i), "required", "The part_number field is required."));
            }
        }
    } else if parts.is_some() && !parts.as_ref().unwrap().is_null() {
        errors.push(verror("parts", "array", "The parts must be an array."));
    }

    if !errors.is_empty() {
        return Err(ApiError::validation_errors(errors));
    }

    let final_checksum = if successful {
        Some(format!("{}:{}", checksum_type.clone().unwrap(), checksum.clone().unwrap()))
    } else {
        None
    };
    let final_bytes = if successful { size.unwrap_or(0) } else { 0 };
    let final_locked = if successful { model.is_locked } else { false };

    state.db.update_backup_status(model.id, successful, final_checksum, final_bytes, Utc::now(), final_locked).await?;

    // activity log
    let event_name = if successful { "server:backup.complete" } else { "server:backup.fail" };
    let props = json!({"name": model.name});
    let props_str = serde_json::to_string(&props).unwrap();
    let log_id = state.db.create_activity_log(event_name, "127.0.0.1", &props_str, Utc::now(), None, None).await?;
    state.db.create_activity_subject(log_id, "Pterodactyl\\Models\\Server", server.id as i64).await?;
    state.db.create_activity_subject(log_id, "Pterodactyl\\Models\\Backup", model.id).await?;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn backup_restore(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(backup): Path<String>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<StatusCode> {
    let node = remote_node(&state, &headers).await?;
    let body = json_object(payload)?;
    let successful = match body.get("successful") {
        None => return Err(ApiError::validation_errors(vec![verror("successful", "required", "The successful field is required.")])),
        Some(v) => match parse_bool(Some(v)) {
            Some(b) => b,
            None => return Err(ApiError::validation_errors(vec![verror("successful", "boolean", "The successful field must be true or false.")])),
        }
    };

    let model = state.db.get_backup_by_uuid(&backup).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    let server = state.db.get_server_by_id(model.server_id).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    if server.node_id != node.id {
        return Err(ApiError::forbidden("Requesting node does not have permission to access this server."));
    }

    // update server status null
    let mut server = server;
    server.status = None;
    state.db.save_server(&server).await?;

    let event_name = if successful { "server:backup.restore-complete" } else { "server:backup.restore-failed" };
    let props = json!({"name": model.name});
    let props_str = serde_json::to_string(&props).unwrap();
    let log_id = state.db.create_activity_log(event_name, "127.0.0.1", &props_str, Utc::now(), None, None).await?;
    state.db.create_activity_subject(log_id, "Pterodactyl\\Models\\Server", server.id as i64).await?;
    state.db.create_activity_subject(log_id, "Pterodactyl\\Models\\Backup", model.id).await?;

    Ok(StatusCode::NO_CONTENT)
}
