use crate::api::handlers::servers::find_accessible_server;
use crate::api::handlers::require_server_permission;
use crate::auth::ClientAuth;
use crate::crypto;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

async fn wings(
    state: &AppState,
    server: &crate::models::ServerRow,
    method: &str,
    path: &str,
    query: &[(&str, String)],
    body: Option<Value>,
    timeout: u64,
) -> Result<reqwest::Response, ApiError> {
    let token = crypto::decrypt_laravel(&server.node_daemon_token, &state.config.app_key)
        .map_err(|e| ApiError::internal(format!("node token decrypt failed: {e}")))?;
    let url = format!("{}://{}:{}{}", server.node_scheme, server.node_fqdn, server.node_listen, path.replace("{uuid}", &server.uuid));
    let client = reqwest::Client::builder().timeout(Duration::from_secs(timeout)).build().map_err(ApiError::internal)?;
    let mut req = match method {
        "GET" => client.get(&url),
        "POST" => client.post(&url),
        "PUT" => client.put(&url),
        "DELETE" => client.delete(&url),
        _ => return Err(ApiError::internal("unsupported method")),
    };
    req = req.bearer_auth(format!("{}.{}", server.node_daemon_token_id, token));
    for (k, v) in query {
        req = req.query(&[(k, v)]);
    }
    if let Some(b) = body {
        req = req.json(&b);
    }
    req.send().await.map_err(|e| ApiError::bad_gateway(format!("Unable to connect to the server daemon: {e}")))
}

pub async fn directory(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "file.read").await?;
    let dir = params.get("directory").cloned().unwrap_or_else(|| "/".to_string());
    let path = format!("/api/servers/{}/files/list-directory", server.uuid);
    let resp = wings(&state, &server, "GET", &path, &[("directory", dir)], None, 30).await?;
    let json: Value = resp.json().await.map_err(ApiError::internal)?;
    let mut data = Vec::new();
    if let Some(arr) = json.get("data").and_then(|v| v.as_array()) {
        for item in arr {
            data.push(json!({
                "object": "file_object",
                "attributes": {
                    "name": item.get("name").cloned().unwrap_or(Value::Null),
                    "mode": item.get("mode").cloned().unwrap_or(Value::Null),
                    "mode_bits": item.get("mode_bits").cloned().unwrap_or(Value::Null),
                    "size": item.get("size").cloned().unwrap_or(Value::Null),
                    "is_file": item.get("file").cloned().unwrap_or(Value::Bool(true)),
                    "is_symlink": item.get("symlink").cloned().unwrap_or(Value::Bool(false)),
                    "mimetype": item.get("mime").cloned().unwrap_or(json!("application/octet-stream")),
                    "created_at": item.get("created").cloned().unwrap_or(Value::Null),
                    "modified_at": item.get("modified").cloned().unwrap_or(Value::Null),
                }
            }));
        }
    }
    Ok(Json(json!({"object":"list","data":data})))
}

pub async fn contents(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResult<Response> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "file.read-content").await?;
    let file = params.get("file").cloned().unwrap_or_default();
    let path = format!("/api/servers/{}/files/contents", server.uuid);
    let token = crypto::decrypt_laravel(&server.node_daemon_token, &state.config.app_key).map_err(|e| ApiError::internal(format!("node token decrypt failed: {e}")))?;
    let url = format!("{}://{}:{}{}", server.node_scheme, server.node_fqdn, server.node_listen, path);
    let client = reqwest::Client::builder().timeout(Duration::from_secs(30)).build().map_err(ApiError::internal)?;
    let resp = client.get(&url).query(&[("file", &file)]).bearer_auth(format!("{}.{}", server.node_daemon_token_id, token)).send().await.map_err(|e| ApiError::bad_gateway(format!("Unable to connect to the server daemon: {e}")))?;
    let text = resp.text().await.map_err(ApiError::internal)?;
    let response = Response::builder().status(StatusCode::OK).header("content-type", "text/plain").body(axum::body::Body::from(text)).map_err(ApiError::internal)?;
    Ok(response)
}

pub async fn download(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "file.read").await?;
    let file = params.get("file").cloned().unwrap_or_default();
    let node_key = crypto::decrypt_laravel(&server.node_daemon_token, &state.config.app_key).map_err(|e| ApiError::internal(format!("node token decrypt failed: {e}")))?;
    let audience = format!("{}://{}:{}", server.node_scheme, server.node_fqdn, server.node_listen);
    let expires = chrono::Utc::now() + chrono::Duration::minutes(15);
    let token = crypto::issue_node_jwt(&node_key, &state.config.app_url, &audience, &format!("{}{}", auth.0.user.id, server.uuid), expires, Some(&auth.0.user.uuid), &[
        ("file_path".to_string(), json!(file)),
        ("server_uuid".to_string(), json!(server.uuid)),
    ], "file-download").map_err(ApiError::internal)?;
    let url = format!("{}/download/file?token={}", audience, token);
    Ok(Json(json!({"object":"signed_url","attributes":{"url":url}})))
}

pub async fn rename(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<StatusCode> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "file.update").await?;
    let body = crate::api::handlers::json_object(payload)?;
    let root = body.get("root").and_then(|v| v.as_str()).map(|s| s.to_string());
    let files = body.get("files").cloned().unwrap_or(json!([]));
    let path = format!("/api/servers/{}/files/rename", server.uuid);
    let mut obj = json!({"files": files});
    if let Some(r) = root { obj["root"] = json!(r); }
    let _ = wings(&state, &server, "PUT", &path, &[], Some(obj), 30).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn copy(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<StatusCode> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "file.create").await?;
    let body = crate::api::handlers::json_object(payload)?;
    let location = body.get("location").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let path = format!("/api/servers/{}/files/copy", server.uuid);
    let _ = wings(&state, &server, "POST", &path, &[], Some(json!({"location": location})), 30).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn write_file(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
    Query(params): Query<HashMap<String, String>>,
    body: Bytes,
) -> ApiResult<StatusCode> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "file.update").await?;
    let file = params.get("file").cloned().unwrap_or_default();
    let path = format!("/api/servers/{}/files/write", server.uuid);
    let token = crypto::decrypt_laravel(&server.node_daemon_token, &state.config.app_key).map_err(|e| ApiError::internal(format!("node token decrypt failed: {e}")))?;
    let url = format!("{}://{}:{}{}", server.node_scheme, server.node_fqdn, server.node_listen, path);
    let client = reqwest::Client::builder().timeout(Duration::from_secs(30)).build().map_err(ApiError::internal)?;
    let content = String::from_utf8_lossy(&body).to_string();
    let _ = client.post(&url).query(&[("file", &file)]).bearer_auth(format!("{}.{}", server.node_daemon_token_id, token)).body(content).send().await.map_err(|e| ApiError::bad_gateway(format!("Unable to connect to the server daemon: {e}")))?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn compress(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "file.archive").await?;
    let body = crate::api::handlers::json_object(payload)?;
    let root = body.get("root").and_then(|v| v.as_str()).unwrap_or("/").to_string();
    let files = body.get("files").cloned().unwrap_or(json!([]));
    let path = format!("/api/servers/{}/files/compress", server.uuid);
    let resp = wings(&state, &server, "POST", &path, &[], Some(json!({"root": root, "files": files})), 900).await?;
    let json: Value = resp.json().await.map_err(ApiError::internal)?;
    // daemon returns file object
    let item = json.get("data").cloned().unwrap_or(json!({}));
    let out = json!({
        "object": "file_object",
        "attributes": {
            "name": item.get("name").cloned().unwrap_or(Value::Null),
            "mode": item.get("mode").cloned().unwrap_or(Value::Null),
            "mode_bits": item.get("mode_bits").cloned().unwrap_or(Value::Null),
            "size": item.get("size").cloned().unwrap_or(Value::Null),
            "is_file": item.get("file").cloned().unwrap_or(Value::Bool(true)),
            "is_symlink": item.get("symlink").cloned().unwrap_or(Value::Bool(false)),
            "mimetype": item.get("mime").cloned().unwrap_or(json!("application/octet-stream")),
            "created_at": item.get("created").cloned().unwrap_or(Value::Null),
            "modified_at": item.get("modified").cloned().unwrap_or(Value::Null),
        }
    });
    Ok(Json(out))
}

pub async fn decompress(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<StatusCode> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "file.archive").await?;
    let body = crate::api::handlers::json_object(payload)?;
    let root = body.get("root").and_then(|v| v.as_str()).unwrap_or("/").to_string();
    let file = body.get("file").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let path = format!("/api/servers/{}/files/decompress", server.uuid);
    let _ = wings(&state, &server, "POST", &path, &[], Some(json!({"root": root, "file": file})), 900).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<StatusCode> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "file.delete").await?;
    let body = crate::api::handlers::json_object(payload)?;
    let root = body.get("root").and_then(|v| v.as_str()).unwrap_or("/").to_string();
    let files = body.get("files").cloned().unwrap_or(json!([]));
    let path = format!("/api/servers/{}/files/delete", server.uuid);
    let _ = wings(&state, &server, "POST", &path, &[], Some(json!({"root": root, "files": files})), 30).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn create_folder(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<StatusCode> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "file.create").await?;
    let body = crate::api::handlers::json_object(payload)?;
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let root = body.get("root").and_then(|v| v.as_str()).unwrap_or("/").to_string();
    let path = format!("/api/servers/{}/files/create-directory", server.uuid);
    let _ = wings(&state, &server, "POST", &path, &[], Some(json!({"name": name, "path": root})), 30).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn chmod(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<StatusCode> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "file.update").await?;
    let body = crate::api::handlers::json_object(payload)?;
    let root = body.get("root").and_then(|v| v.as_str()).unwrap_or("/").to_string();
    let files = body.get("files").cloned().unwrap_or(json!([]));
    let path = format!("/api/servers/{}/files/chmod", server.uuid);
    let _ = wings(&state, &server, "POST", &path, &[], Some(json!({"root": root, "files": files})), 30).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn upload_url(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    require_server_permission(&state, &auth.0, &server, "file.create").await?;
    let node_key = crypto::decrypt_laravel(&server.node_daemon_token, &state.config.app_key).map_err(|e| ApiError::internal(format!("node token decrypt failed: {e}")))?;
    let audience = format!("{}://{}:{}", server.node_scheme, server.node_fqdn, server.node_listen);
    let expires = chrono::Utc::now() + chrono::Duration::minutes(15);
    let token = crypto::issue_node_jwt(&node_key, &state.config.app_url, &audience, &format!("{}{}", auth.0.user.id, server.uuid), expires, Some(&auth.0.user.uuid), &[
        ("server_uuid".to_string(), json!(server.uuid)),
    ], "file-upload").map_err(ApiError::internal)?;
    let url = format!("{}/upload/file?token={}", audience, token);
    Ok(Json(json!({"object":"signed_url","attributes":{"url":url}})))
}
