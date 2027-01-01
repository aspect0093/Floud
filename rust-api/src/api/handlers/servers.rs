use crate::api::handlers::{client_server_json, json_object, load_server_view, user_permissions_on};
use crate::auth::ClientAuth;
use crate::crypto::decrypt_laravel;
use crate::error::{ApiError, ApiResult};
use crate::models::ServerRow;
use crate::state::AppState;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use std::time::Duration;

pub async fn find_accessible_server(
    state: &AppState,
    auth: &ClientAuth,
    identifier: &str,
) -> ApiResult<ServerRow> {
    let server = state.db.get_server_by_identifier(identifier)
        .await?
        .ok_or_else(|| ApiError::not_found("The requested server could not be found."))?;
    if !state.db.is_server_accessible(&server, auth.0.user.id, auth.0.user.root_admin).await? {
        return Err(ApiError::forbidden(
            "You do not have permission to access this server.",
        ));
    }
    Ok(server)
}

/// GET /api/client/servers/{server}
pub async fn client_view(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
) -> ApiResult<Json<Value>> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    let view = load_server_view(&state, &auth.0, &server).await?;
    let permissions = user_permissions_on(&state, &auth.0, &server).await?;
    let mut body = client_server_json(&state, &auth.0, &server, &view);
    if let Some(map) = body.as_object_mut() {
        map.insert(
            "meta".into(),
            json!({
                "is_server_owner": auth.0.user.id == server.owner_id,
                "user_permissions": permissions,
            }),
        );
    }
    Ok(Json(body))
}

async fn send_to_wings(
    state: &AppState,
    server: &ServerRow,
    path: &str,
    payload: Value,
    offline_detail: &str,
) -> ApiResult<()> {
    let node_token = decrypt_laravel(&server.node_daemon_token, &state.config.app_key)
        .map_err(|error| ApiError::internal(format!("node token decrypt failed: {error}")))?;
    let url = format!(
        "{}://{}:{}/api/servers/{}{}",
        server.node_scheme, server.node_fqdn, server.node_listen, server.uuid, path
    );
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(ApiError::internal)?;
    let response = client
        .post(&url)
        .bearer_auth(format!("{}.{}", server.node_daemon_token_id, node_token))
        .json(&payload)
        .send()
        .await
        .map_err(|error| {
            ApiError::bad_gateway(format!(
                "Unable to connect to the server daemon: {error}"
            ))
        })?;
    if response.status().is_success() {
        Ok(())
    } else if response.status().as_u16() == 502 {
        Err(ApiError::bad_gateway(offline_detail))
    } else {
        Err(ApiError::bad_gateway(format!(
            "The server daemon responded with HTTP {}.",
            response.status().as_u16()
        )))
    }
}

/// POST /api/client/servers/{server}/power
pub async fn power(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Response> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    let body = json_object(payload)?;
    let signal = body
        .get("signal")
        .and_then(|value| value.as_str())
        .map(|value| value.trim().to_string())
        .ok_or_else(|| ApiError::validation("The signal field is required."))?;
    if !matches!(signal.as_str(), "start" | "stop" | "restart" | "kill") {
        return Err(ApiError::validation("The selected signal is invalid."));
    }
    send_to_wings(
        &state,
        &server,
        "/power",
        json!({ "signal": signal }),
        "Server must be online in order to send commands.",
    )
    .await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// POST /api/client/servers/{server}/command
pub async fn command(
    State(state): State<AppState>,
    auth: ClientAuth,
    Path(identifier): Path<String>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Response> {
    let server = find_accessible_server(&state, &auth, &identifier).await?;
    let body = json_object(payload)?;
    let command = body
        .get("command")
        .and_then(|value| value.as_str())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::validation("The command field is required."))?;
    send_to_wings(
        &state,
        &server,
        "/command",
        json!({ "command": command }),
        "Server must be online in order to send commands.",
    )
    .await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
