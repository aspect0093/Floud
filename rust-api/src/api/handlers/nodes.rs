use crate::api::handlers::{json_object, page_params, query_filter};
use crate::auth::{ApplicationAuth, ACL_READ, ACL_WRITE};
use crate::crypto::{encrypt_laravel, random_string};
use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::resources::{app_allocation_json, list_envelope, node_json};
use crate::state::AppState;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// GET /api/application/nodes
pub async fn index(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    if !auth.0.can("nodes", ACL_READ) {
        return Err(ApiError::unauthorized_action());
    }
    let (page, per_page) = page_params(&query);
    let (nodes, total) = state.db.list_nodes(page, per_page).await?;
    let data = nodes.iter().map(|node| node_json(node, false)).collect();
    Ok(Json(list_envelope(data, total, per_page, page)))
}

/// GET /api/application/nodes/{node}
pub async fn view(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Path(node_id): Path<String>,
) -> ApiResult<Json<Value>> {
    if !auth.0.can("nodes", ACL_READ) {
        return Err(ApiError::unauthorized_action());
    }
    let id: u32 = node_id
        .parse()
        .map_err(|_| ApiError::not_found("The requested node could not be found."))?;
    let node = state.db.get_node(id)
        .await?
        .ok_or_else(|| ApiError::not_found("The requested node could not be found."))?;
    Ok(Json(node_json(&node, true)))
}


/// GET /api/application/nodes/{node}/allocations
pub async fn allocations(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Path(node_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    if !auth.0.can("allocations", ACL_READ) {
        return Err(ApiError::unauthorized_action());
    }
    let id: u32 = node_id
        .parse()
        .map_err(|_| ApiError::not_found("The requested node could not be found."))?;
    state
        .db
        .get_node(id)
        .await?
        .ok_or_else(|| ApiError::not_found("The requested node could not be found."))?;
    let (page, per_page) = page_params(&query);
    let (mut rows, total) = state.db.node_allocations(id, page, per_page).await?;
    if let Some(ip) = query_filter(&query, "ip") {
        rows.retain(|row| row.ip == ip);
    }
    if let Some(port) = query_filter(&query, "port") {
        let port: Option<u16> = port.parse().ok();
        rows.retain(|row| Some(row.port) == port);
    }
    if let Some(alias) = query_filter(&query, "ip_alias") {
        let needle = alias.to_lowercase();
        rows.retain(|row| {
            row.ip_alias
                .as_deref()
                .map(|value| value.to_lowercase().contains(&needle))
                .unwrap_or(false)
        });
    }
    if let Some(raw_server) = query.get("filter[server_id]") {
        let trimmed = raw_server.trim();
        match trimmed.parse::<u32>() {
            Ok(server_id) if !trimmed.is_empty() => rows.retain(|row| row.server_id == Some(server_id)),
            _ => rows.retain(|row| row.server_id.is_none()),
        }
    }
    let total = total.min(rows.len() as u64);
    let data: Vec<Value> = rows.iter().map(app_allocation_json).collect();
    Ok(Json(list_envelope(data, total, per_page, page)))
}


fn bool_field(map: &Map<String, Value>, key: &str) -> Option<bool> {
    match map.get(key) {
        None | Some(Value::Null) => None,
        Some(Value::Bool(v)) => Some(*v),
        Some(Value::Number(n)) => Some(n.as_i64().unwrap_or(0) != 0),
        Some(_) => None,
    }
}

fn string_field(map: &Map<String, Value>, key: &str) -> Option<String> {
    map.get(key).and_then(|v| v.as_str()).map(|s| s.to_string())
}

fn i64_field(map: &Map<String, Value>, key: &str) -> Option<i64> {
    match map.get(key) {
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) => s.parse::<i64>().ok(),
        _ => None,
    }
}

/// POST /api/application/nodes
pub async fn store(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Response> {
    if !auth.0.can("nodes", ACL_WRITE) {
        return Err(ApiError::unauthorized_action());
    }
    let body = json_object(payload)?;
    let name = string_field(&body, "name")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| ApiError::validation("The name field is required."))?;
    let location_id = i64_field(&body, "location_id")
        .ok_or_else(|| ApiError::validation("The location field is required."))? as u32;
    state.db.get_location(location_id).await?
        .ok_or_else(|| ApiError::validation("The selected location is invalid."))?;
    let fqdn = string_field(&body, "fqdn")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| ApiError::validation("The fqdn field is required."))?;
    let scheme = string_field(&body, "scheme")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "https".to_string());
    let memory = i64_field(&body, "memory").unwrap_or(1024) as u32;
    let disk = i64_field(&body, "disk").unwrap_or(10240) as u32;
    let memory_overallocate = i64_field(&body, "memory_overallocate").unwrap_or(0) as i32;
    let disk_overallocate = i64_field(&body, "disk_overallocate").unwrap_or(0) as i32;
    let upload_size = i64_field(&body, "upload_size").unwrap_or(100) as u32;
    let daemon_listen = i64_field(&body, "daemon_listen").unwrap_or(8080) as u16;
    let daemon_sftp = i64_field(&body, "daemon_sftp").unwrap_or(2022) as u16;
    let daemon_base = string_field(&body, "daemon_base")
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "/var/lib/pterodactyl/volumes".to_string());

    let daemon_token_id = random_string(16);
    let daemon_secret = random_string(64);
    let key = &state.config.app_key;
    let daemon_token = encrypt_laravel(&daemon_secret, key).map_err(ApiError::internal)?;

    let input = db::nodes::NodeCreate {
        public: bool_field(&body, "public").unwrap_or(true),
        name,
        description: string_field(&body, "description"),
        location_id,
        fqdn,
        scheme,
        behind_proxy: bool_field(&body, "behind_proxy").unwrap_or(false),
        maintenance_mode: bool_field(&body, "maintenance_mode").unwrap_or(false),
        memory,
        memory_overallocate,
        disk,
        disk_overallocate,
        upload_size,
        daemon_base,
        daemon_sftp,
        daemon_listen,
        daemon_token_id,
        daemon_token,
    };
    let node = state.db.create_node(&input).await?;
    state.cache.clear().await;
    let mut resource = node_json(&node, true);
    if let Some(map) = resource.as_object_mut() {
        map.insert("meta".into(), json!({"resource": format!("{}/api/application/nodes/{}", state.config.app_url, node.id)}));
    }
    Ok((StatusCode::CREATED, Json(resource)).into_response())
}

/// PATCH /api/application/nodes/{node}
pub async fn update(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Path(node_id): Path<String>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    if !auth.0.can("nodes", ACL_WRITE) {
        return Err(ApiError::unauthorized_action());
    }
    let body = json_object(payload)?;
    let id: u32 = node_id.parse().map_err(|_| ApiError::not_found("The requested node could not be found."))?;
    let mut node = state.db.get_node(id).await?
        .ok_or_else(|| ApiError::not_found("The requested node could not be found."))?;

    if let Some(v) = string_field(&body, "name") { if !v.trim().is_empty() { node.name = v.trim().to_string(); } }
    if body.contains_key("description") { node.description = string_field(&body, "description"); }
    if let Some(v) = i64_field(&body, "location_id") {
        let lid = v as u32;
        state.db.get_location(lid).await?.ok_or_else(|| ApiError::validation("The selected location is invalid."))?;
        node.location_id = lid;
    }
    if let Some(v) = string_field(&body, "fqdn") { if !v.trim().is_empty() { node.fqdn = v.trim().to_string(); } }
    if let Some(v) = string_field(&body, "scheme") { if !v.trim().is_empty() { node.scheme = v.trim().to_string(); } }
    if let Some(v) = bool_field(&body, "public") { node.public = v; }
    if let Some(v) = bool_field(&body, "behind_proxy") { node.behind_proxy = v; }
    if let Some(v) = bool_field(&body, "maintenance_mode") { node.maintenance_mode = v; }
    if let Some(v) = i64_field(&body, "memory") { node.memory = v as u32; }
    if let Some(v) = i64_field(&body, "memory_overallocate") { node.memory_overallocate = v as i32; }
    if let Some(v) = i64_field(&body, "disk") { node.disk = v as u32; }
    if let Some(v) = i64_field(&body, "disk_overallocate") { node.disk_overallocate = v as i32; }
    if let Some(v) = i64_field(&body, "upload_size") { node.upload_size = v as u32; }
    if let Some(v) = i64_field(&body, "daemon_listen") { node.daemon_listen = v as u16; }
    if let Some(v) = i64_field(&body, "daemon_sftp") { node.daemon_sftp = v as u16; }
    if let Some(v) = string_field(&body, "daemon_base") { if !v.trim().is_empty() { node.daemon_base = v.trim().to_string(); } }

    if bool_field(&body, "reset_secret").unwrap_or(false) {
        let new_id = random_string(16);
        let new_secret = random_string(64);
        let key = &state.config.app_key;
        node.daemon_token_id = new_id;
        node.daemon_token = encrypt_laravel(&new_secret, key).map_err(ApiError::internal)?;
    }

    let node = state.db.save_node(&node).await?;
    state.cache.clear().await;
    Ok(Json(node_json(&node, true)))
}

/// DELETE /api/application/nodes/{node}
pub async fn delete(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Path(node_id): Path<String>,
) -> ApiResult<Response> {
    if !auth.0.can("nodes", ACL_WRITE) {
        return Err(ApiError::unauthorized_action());
    }
    let id: u32 = node_id.parse().map_err(|_| ApiError::not_found("The requested node could not be found."))?;
    state.db.get_node(id).await?.ok_or_else(|| ApiError::not_found("The requested node could not be found."))?;
    if state.db.count_servers_by_node(id).await? > 0 {
        return Err(ApiError::conflict("A node must have no servers linked to it in order to be deleted."));
    }
    state.db.delete_node(id).await?;
    state.cache.clear().await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// GET /api/application/nodes/{node}/configuration
pub async fn configuration(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Path(node_id): Path<String>,
) -> ApiResult<Json<Value>> {
    if !auth.0.can("nodes", ACL_WRITE) {
        return Err(ApiError::unauthorized_action());
    }
    let id: u32 = node_id.parse().map_err(|_| ApiError::not_found("The requested node could not be found."))?;
    let node = state.db.get_node(id).await?.ok_or_else(|| ApiError::not_found("The requested node could not be found."))?;
    let key = &state.config.app_key;
    let token = crate::crypto::decrypt_laravel(&node.daemon_token, key).map_err(ApiError::internal)?;
    let allowed_mounts: Vec<String> = vec![];
    let config = json!({
        "debug": false,
        "uuid": node.uuid,
        "token_id": node.daemon_token_id,
        "token": token,
        "api": {
            "host": "0.0.0.0",
            "port": node.daemon_listen,
            "ssl": {
                "enabled": !node.behind_proxy && node.scheme == "https",
                "cert": format!("/etc/letsencrypt/live/{}/fullchain.pem", node.fqdn.to_lowercase()),
                "key": format!("/etc/letsencrypt/live/{}/privkey.pem", node.fqdn.to_lowercase()),
            },
            "upload_limit": node.upload_size,
        },
        "system": {
            "data": node.daemon_base,
            "sftp": { "bind_port": node.daemon_sftp },
        },
        "allowed_mounts": allowed_mounts,
        "remote": state.config.app_url.trim_end_matches('/'),
    });
    Ok(Json(config))
}

/// GET /api/application/nodes/deployable
pub async fn deployable(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    if !auth.0.can("nodes", ACL_READ) {
        return Err(ApiError::unauthorized_action());
    }
    let memory: u64 = query.get("memory").and_then(|v| v.parse().ok()).unwrap_or(0);
    let disk: u64 = query.get("disk").and_then(|v| v.parse().ok()).unwrap_or(0);
    let location_ids: Vec<u32> = query.get("location_ids").map(|s| s.split(',').filter_map(|x| x.trim().parse().ok()).collect()).unwrap_or_default();
    let _egg_id: Option<u32> = query.get("egg").and_then(|v| v.parse().ok());
    let (nodes, _) = state.db.list_nodes(1, 1000).await?;
    let mut viable = Vec::new();
    for node in nodes {
        let mem_cap = node.memory as u64 + (node.memory as u64 * node.memory_overallocate.max(0) as u64) / 100;
        let disk_cap = node.disk as u64 + (node.disk as u64 * node.disk_overallocate.max(0) as u64) / 100;
        let sums = (node.sum_memory, node.sum_disk);
        if sums.0 + memory > mem_cap { continue; }
        if sums.1 + disk > disk_cap { continue; }
        if !location_ids.is_empty() && !location_ids.contains(&node.location_id) { continue; }
        viable.push(node_json(&node, true));
    }
    if viable.is_empty() {
        return Err(ApiError::conflict("No nodes satisfying the requirements specified could be found."));
    }
    // pagination
    let page: u32 = query.get("page").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
    let per_page: u32 = query.get("per_page").and_then(|v| v.parse().ok()).unwrap_or(50).clamp(1,100);
    let total = viable.len() as u64;
    let offset = ((page-1)*per_page) as usize;
    let data: Vec<Value> = viable.into_iter().skip(offset).take(per_page as usize).collect();
    Ok(Json(list_envelope(data, total, per_page, page)))
}

/// Node allocations store
pub async fn allocations_store(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Path(node_id): Path<String>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Response> {
    if !auth.0.can("allocations", ACL_WRITE) {
        return Err(ApiError::unauthorized_action());
    }
    let body = json_object(payload)?;
    let id: u32 = node_id.parse().map_err(|_| ApiError::not_found("The requested node could not be found."))?;
    state.db.get_node(id).await?.ok_or_else(|| ApiError::not_found("The requested node could not be found."))?;
    let ip = string_field(&body, "ip").unwrap_or_default();
    if ip.trim().is_empty() { return Err(ApiError::validation("The ip field is required.")); }
    let alias = string_field(&body, "alias");
    let ports_val = body.get("ports").cloned().unwrap_or(Value::Array(vec![]));
    let ports: Vec<String> = match ports_val {
        Value::Array(arr) => arr.into_iter().filter_map(|v| v.as_str().map(|s| s.to_string()).or_else(|| v.as_i64().map(|n| n.to_string()))).collect(),
        _ => vec![],
    };
    if ports.is_empty() { return Err(ApiError::validation("The ports field is required.")); }

    // Expand IP (simple IPv4/CIDR 25-32) and ports
    let mut ips = Vec::new();
    if ip.contains('/') {
        let parts: Vec<&str> = ip.split('/').collect();
        if parts.len() == 2 {
            if let (Ok(base), Ok(bits)) = (parts[0].parse::<std::net::Ipv4Addr>(), parts[1].parse::<u8>()) {
                if bits >= 25 && bits <= 32 {
                    let base_u32 = u32::from(base);
                    let mask = if bits == 32 { u32::MAX } else { !((1u32 << (32-bits)) - 1) };
                    let network = base_u32 & mask;
                    let count = 1u32 << (32-bits);
                    for i in 0..count {
                        ips.push(std::net::Ipv4Addr::from(network + i).to_string());
                    }
                } else {
                    ips.push(ip.clone());
                }
            } else { ips.push(ip.clone()); }
        } else { ips.push(ip.clone()); }
    } else {
        ips.push(ip.clone());
    }

    for ipstr in &ips {
        for portstr in &ports {
            let port_nums: Vec<u16> = if let Some(caps) = regex_lite(portstr) {
                caps
            } else if let Ok(p) = portstr.parse::<u16>() {
                if p <= 1024 { continue; } else { vec![p] }
            } else { continue; };
            for port in port_nums {
                let _ = state.db.create_allocation(id, ipstr, alias.as_deref(), port).await;
            }
        }
    }
    state.cache.clear().await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

fn regex_lite(range: &str) -> Option<Vec<u16>> {
    // returns Some(vec) if range like "a-b"
    if let Some((a,b)) = range.split_once('-') {
        if let (Ok(start), Ok(end)) = (a.parse::<u16>(), b.parse::<u16>()) {
            if start <= 1024 || start > end { return None; }
            if (end as i32 - start as i32) > 1000 { return None; }
            return Some((start..=end).collect());
        }
    }
    None
}

/// DELETE /api/application/nodes/{node}/allocations/{allocation}
pub async fn allocation_delete(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Path((node_id, alloc_id)): Path<(String, String)>,
) -> ApiResult<Response> {
    if !auth.0.can("allocations", ACL_WRITE) {
        return Err(ApiError::unauthorized_action());
    }
    let nid: u32 = node_id.parse().map_err(|_| ApiError::not_found("The requested node could not be found."))?;
    let aid: u32 = alloc_id.parse().map_err(|_| ApiError::not_found("The requested allocation could not be found."))?;
    state.db.get_node(nid).await?.ok_or_else(|| ApiError::not_found("The requested node could not be found."))?;
    // ensure allocation exists and belongs to node; delete if no server
    let allocs = state.db.node_allocations(nid, 1, 1000).await?.0;
    let alloc = allocs.into_iter().find(|a| a.id == aid)
        .ok_or_else(|| ApiError::not_found("The requested allocation could not be found."))?;
    if alloc.server_id.is_some() {
        return Err(ApiError::conflict("A server is currently assigned to this allocation."));
    }
    state.db.delete_allocation(aid).await?;
    state.cache.clear().await;
    Ok(StatusCode::NO_CONTENT.into_response())
}
