use crate::api::handlers::json_object;
use crate::auth::AdminSession;
use crate::db::users::NewUser;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::response::Json;
use serde_json::{json, Value};
use std::collections::HashMap;

fn str_field(body: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    body.get(key).and_then(|v| v.as_str()).map(|s| s.to_string()).filter(|s| !s.is_empty())
}

pub async fn version(_admin: AdminSession, State(_state): State<AppState>) -> ApiResult<Json<Value>> {
    Ok(Json(json!({"current":"1.0.0","latest":"1.0.0","is_latest":true,"daemon":"1.0.0","discord":"https://pterodactyl.io/discord","donations":"https://github.com/sponsors/pterodactyl"})))
}
pub async fn languages(_admin: AdminSession, State(_state): State<AppState>) -> ApiResult<Json<Value>> {
    Ok(Json(json!({"en":"English"})))
}

// USERS
pub async fn users_index(_admin: AdminSession, State(state): State<AppState>, Query(params): Query<HashMap<String,String>>) -> ApiResult<Json<Value>> {
    let page: u32 = params.get("page").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
    let per_page: u32 = params.get("per_page").and_then(|v| v.parse().ok()).unwrap_or(50).max(1);
    let filters = crate::db::users::UserFilters { email: params.get("email").cloned(), uuid: params.get("uuid").cloned(), username: params.get("username").cloned(), external_id: params.get("external_id").cloned(), sort: params.get("sort").cloned().unwrap_or_else(|| "id".to_string()), page, per_page };
    let (users, total) = state.db.list_users(&filters).await?;
    Ok(Json(json!({"data": users, "meta": {"pagination": {"total": total, "count": users.len(), "per_page": per_page, "current_page": page}}})))
}
pub async fn users_view(_admin: AdminSession, State(state): State<AppState>, Path(user): Path<u32>) -> ApiResult<Json<Value>> {
    let u = state.db.get_user_by_id(user).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    Ok(Json(json!({"data": u})))
}
pub async fn users_store(_admin: AdminSession, State(state): State<AppState>, payload: Result<Json<Value>, JsonRejection>) -> ApiResult<Json<Value>> {
    let body = json_object(payload)?;
    let map = body;
    let username = str_field(&map, "username").unwrap_or_default().to_ascii_lowercase();
    let email = str_field(&map, "email").unwrap_or_default();
    let password = str_field(&map, "password").unwrap_or_default();
    if username.is_empty() || email.is_empty() || password.is_empty() { return Err(ApiError::validation("Missing required fields.")); }
    let rounds = state.config.bcrypt_rounds;
    let hash = tokio::task::spawn_blocking(move || bcrypt::hash(password, rounds)).await.map_err(ApiError::internal)?.map_err(ApiError::internal)?;
    let root_admin = map.get("root_admin").and_then(|v| v.as_bool()).unwrap_or(false);
    let user = state.db.create_user(&NewUser { external_id: str_field(&map, "external_id"), username, email, name_first: str_field(&map, "first_name"), name_last: str_field(&map, "last_name"), password_hash: hash, language: str_field(&map, "language").unwrap_or_else(|| "en".to_string()), root_admin }).await?;
    Ok(Json(json!({"data": user})))
}
pub async fn users_update(_admin: AdminSession, State(state): State<AppState>, Path(user): Path<u32>, payload: Result<Json<Value>, JsonRejection>) -> ApiResult<Json<Value>> {
    let body = json_object(payload)?;
    let map = body;
    let mut u = state.db.get_user_by_id(user).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    if let Some(v) = str_field(&map, "username") { u.username = v.to_ascii_lowercase(); }
    if let Some(v) = str_field(&map, "email") { u.email = v; }
    if let Some(v) = str_field(&map, "first_name") { u.name_first = Some(v); }
    if let Some(v) = str_field(&map, "last_name") { u.name_last = Some(v); }
    if let Some(v) = str_field(&map, "language") { u.language = v; }
    if let Some(v) = map.get("root_admin").and_then(|x| x.as_bool()) { u.root_admin = v; }
    if let Some(v) = str_field(&map, "password") {
        let rounds = state.config.bcrypt_rounds;
        let hash = tokio::task::spawn_blocking(move || bcrypt::hash(v, rounds)).await.map_err(ApiError::internal)?.map_err(ApiError::internal)?;
        u.password = hash;
    }
    let saved = state.db.save_user(&u).await?;
    Ok(Json(json!({"data": saved})))
}
pub async fn users_delete(_admin: AdminSession, State(state): State<AppState>, Path(user): Path<u32>) -> ApiResult<Json<Value>> {
    state.db.delete_user(user).await?;
    Ok(Json(json!({})))
}
pub async fn users_disable_2fa(_admin: AdminSession, State(state): State<AppState>, Path(user): Path<u32>) -> ApiResult<Json<Value>> {
    state.db.update_user_totp(user, None, false).await?;
    Ok(Json(json!({})))
}

// NODES
pub async fn nodes_index(_admin: AdminSession, State(state): State<AppState>, Query(params): Query<HashMap<String,String>>) -> ApiResult<Json<Value>> {
    let page: u32 = params.get("page").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
    let per_page: u32 = params.get("per_page").and_then(|v| v.parse().ok()).unwrap_or(50).max(1);
    let (nodes, total) = state.db.list_nodes(page, per_page).await?;
    Ok(Json(json!({"data": nodes, "meta": {"pagination": {"total": total, "count": nodes.len(), "per_page": per_page, "current_page": page}}})))
}
pub async fn nodes_view(_admin: AdminSession, State(state): State<AppState>, Path(node): Path<u32>) -> ApiResult<Json<Value>> {
    let n = state.db.get_node(node).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    Ok(Json(json!({"data": n})))
}
pub async fn nodes_store(_admin: AdminSession, State(state): State<AppState>, payload: Result<Json<Value>, JsonRejection>) -> ApiResult<Json<Value>> {
    let body = json_object(payload)?;
    let map = body;
    let input = crate::db::nodes::NodeCreate {
        public: map.get("public").and_then(|v| v.as_bool()).unwrap_or(true),
        name: str_field(&map, "name").unwrap_or_default(),
        description: str_field(&map, "description"),
        location_id: map.get("location_id").and_then(|v| v.as_u64()).unwrap_or(1) as u32,
        fqdn: str_field(&map, "fqdn").unwrap_or_default(),
        scheme: str_field(&map, "scheme").unwrap_or_else(|| "https".to_string()),
        behind_proxy: map.get("behind_proxy").and_then(|v| v.as_bool()).unwrap_or(false),
        maintenance_mode: map.get("maintenance_mode").and_then(|v| v.as_bool()).unwrap_or(false),
        memory: map.get("memory").and_then(|v| v.as_u64()).unwrap_or(1024) as u32,
        memory_overallocate: map.get("memory_overallocate").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
        disk: map.get("disk").and_then(|v| v.as_u64()).unwrap_or(1024) as u32,
        disk_overallocate: map.get("disk_overallocate").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
        upload_size: map.get("upload_size").and_then(|v| v.as_u64()).unwrap_or(100) as u32,
        daemon_base: str_field(&map, "daemon_base").unwrap_or_else(|| "/".to_string()),
        daemon_sftp: map.get("daemon_sftp").and_then(|v| v.as_u64()).unwrap_or(2022) as u16,
        daemon_listen: map.get("daemon_listen").and_then(|v| v.as_u64()).unwrap_or(8080) as u16,
        daemon_token_id: str_field(&map, "daemon_token_id").unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
        daemon_token: str_field(&map, "daemon_token").unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
    };
    let node = state.db.create_node(&input).await?;
    Ok(Json(json!({"data": node})))
}
pub async fn nodes_update(_admin: AdminSession, State(state): State<AppState>, Path(node): Path<u32>, payload: Result<Json<Value>, JsonRejection>) -> ApiResult<Json<Value>> {
    let body = json_object(payload)?;
    let map = body;
    let mut n = state.db.get_node(node).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    if let Some(v) = map.get("public").and_then(|x| x.as_bool()) { n.public = v; }
    if let Some(v) = str_field(&map, "name") { n.name = v; }
    if let Some(v) = str_field(&map, "description") { n.description = Some(v); }
    if let Some(v) = map.get("location_id").and_then(|x| x.as_u64()) { n.location_id = v as u32; }
    if let Some(v) = str_field(&map, "fqdn") { n.fqdn = v; }
    if let Some(v) = str_field(&map, "scheme") { n.scheme = v; }
    if let Some(v) = map.get("behind_proxy").and_then(|x| x.as_bool()) { n.behind_proxy = v; }
    if let Some(v) = map.get("maintenance_mode").and_then(|x| x.as_bool()) { n.maintenance_mode = v; }
    if let Some(v) = map.get("memory").and_then(|x| x.as_u64()) { n.memory = v as u32; }
    if let Some(v) = map.get("memory_overallocate").and_then(|x| x.as_i64()) { n.memory_overallocate = v as i32; }
    if let Some(v) = map.get("disk").and_then(|x| x.as_u64()) { n.disk = v as u32; }
    if let Some(v) = map.get("disk_overallocate").and_then(|x| x.as_i64()) { n.disk_overallocate = v as i32; }
    if let Some(v) = map.get("upload_size").and_then(|x| x.as_u64()) { n.upload_size = v as u32; }
    if let Some(v) = str_field(&map, "daemon_base") { n.daemon_base = v; }
    if let Some(v) = map.get("daemon_sftp").and_then(|x| x.as_u64()) { n.daemon_sftp = v as u16; }
    if let Some(v) = map.get("daemon_listen").and_then(|x| x.as_u64()) { n.daemon_listen = v as u16; }
    let saved = state.db.save_node(&n).await?;
    Ok(Json(json!({"data": saved})))
}
pub async fn nodes_delete(_admin: AdminSession, State(state): State<AppState>, Path(node): Path<u32>) -> ApiResult<Json<Value>> {
    state.db.delete_node(node).await?;
    Ok(Json(json!({})))
}

// LOCATIONS
pub async fn locations_index(_admin: AdminSession, State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let (locs, _total) = state.db.list_locations(1, 100).await?;
    Ok(Json(json!({"data": locs})))
}
pub async fn locations_view(_admin: AdminSession, State(state): State<AppState>, Path(loc): Path<u32>) -> ApiResult<Json<Value>> {
    let l = state.db.get_location(loc).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    Ok(Json(json!({"data": l})))
}
pub async fn locations_store(_admin: AdminSession, State(state): State<AppState>, payload: Result<Json<Value>, JsonRejection>) -> ApiResult<Json<Value>> {
    let body = json_object(payload)?;
    let map = body;
    let short = str_field(&map, "short").unwrap_or_default();
    let long = str_field(&map, "long");
    let l = state.db.create_location(&short, long.as_deref()).await?;
    Ok(Json(json!({"data": l})))
}
pub async fn locations_update(_admin: AdminSession, State(state): State<AppState>, Path(loc): Path<u32>, payload: Result<Json<Value>, JsonRejection>) -> ApiResult<Json<Value>> {
    let body = json_object(payload)?;
    let map = body;
    let mut l = state.db.get_location(loc).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    if let Some(v) = str_field(&map, "short") { l.short = v; }
    if let Some(v) = str_field(&map, "long") { l.long = Some(v); }
    let saved = state.db.save_location(&l).await?;
    Ok(Json(json!({"data": saved})))
}
pub async fn locations_delete(_admin: AdminSession, State(state): State<AppState>, Path(loc): Path<u32>) -> ApiResult<Json<Value>> {
    state.db.delete_location(loc).await?;
    Ok(Json(json!({})))
}

// TAGS
pub async fn tags_index(_admin: AdminSession, State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let filters = crate::db::application::TagFilters { name: None, slug: None, legacy_nest_id: None, sort: None };
    let (tags, _total) = state.db.list_tags(&filters, 1, 100).await?;
    Ok(Json(json!({"data": tags})))
}
pub async fn tags_view(_admin: AdminSession, State(state): State<AppState>, Path(tag): Path<u32>) -> ApiResult<Json<Value>> {
    let t = state.db.get_tag(tag).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    Ok(Json(json!({"data": t})))
}

// EGGS
pub async fn eggs_index(_admin: AdminSession, State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let filters = crate::db::application::EggFilters { name: None, tag: None, sort: None };
    let (eggs, _total) = state.db.list_eggs(&filters, 1, 100).await?;
    Ok(Json(json!({"data": eggs})))
}
pub async fn eggs_view(_admin: AdminSession, State(state): State<AppState>, Path(egg): Path<u32>) -> ApiResult<Json<Value>> {
    let e = state.db.get_egg(egg).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    Ok(Json(json!({"data": e})))
}

// SERVERS
pub async fn servers_index(_admin: AdminSession, State(state): State<AppState>, Query(params): Query<HashMap<String,String>>) -> ApiResult<Json<Value>> {
    let page: u32 = params.get("page").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
    let per_page: u32 = params.get("per_page").and_then(|v| v.parse().ok()).unwrap_or(50).max(1);
    let filters = crate::db::servers::AppServerFilters { uuid: None, uuid_short: None, name: None, description: None, image: None, external_id: None, search: None, sort: "id".to_string(), page, per_page };
    let (servers, total) = state.db.list_app_servers(&filters).await?;
    Ok(Json(json!({"data": servers, "meta": {"pagination": {"total": total, "count": servers.len(), "per_page": per_page, "current_page": page}}})))
}
pub async fn servers_view(_admin: AdminSession, State(state): State<AppState>, Path(server): Path<u32>) -> ApiResult<Json<Value>> {
    let s = state.db.get_server_by_id(server).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    Ok(Json(json!({"data": s})))
}
pub async fn servers_delete(_admin: AdminSession, State(state): State<AppState>, Path(server): Path<u32>) -> ApiResult<Json<Value>> {
    state.db.delete_server(server).await?;
    Ok(Json(json!({})))
}

// ALLOCATIONS
pub async fn allocations_index(_admin: AdminSession, State(state): State<AppState>, Path(node): Path<u32>) -> ApiResult<Json<Value>> {
    let (allocs, _total) = state.db.node_allocations(node, 1, 100).await?;
    Ok(Json(json!({"data": allocs})))
}
pub async fn allocations_store(_admin: AdminSession, State(state): State<AppState>, payload: Result<Json<Value>, JsonRejection>) -> ApiResult<Json<Value>> {
    let body = json_object(payload)?;
    let map = body;
    let node_id = map.get("node_id").and_then(|v| v.as_u64()).unwrap_or(1) as u32;
    let ip = str_field(&map, "ip").unwrap_or_default();
    let ip_alias = str_field(&map, "ip_alias");
    let port = map.get("port").and_then(|v| v.as_u64()).unwrap_or(25565) as u16;
    let a = state.db.create_allocation(node_id, &ip, ip_alias.as_deref(), port).await?;
    Ok(Json(json!({"data": a})))
}
pub async fn allocations_view(_admin: AdminSession, State(state): State<AppState>, Path(alloc): Path<u32>) -> ApiResult<Json<Value>> {
    let a = state.db.get_allocation(alloc).await?.ok_or_else(|| ApiError::not_found("not found"))?;
    Ok(Json(json!({"data": a})))
}
pub async fn allocations_delete(_admin: AdminSession, State(state): State<AppState>, Path(alloc): Path<u32>) -> ApiResult<Json<Value>> {
    state.db.delete_allocation(alloc).await?;
    Ok(Json(json!({})))
}
