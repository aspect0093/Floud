use crate::api::handlers::{json_object, page_params};
use crate::auth::{ApplicationAuth, ACL_READ, ACL_WRITE};
use crate::error::{ApiError, ApiResult};
use crate::resources::{list_envelope, location_json};
use crate::state::AppState;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use std::collections::HashMap;

fn string_field(map: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    map.get(key)
        .and_then(|value| value.as_str())
        .map(|value| value.to_string())
}

/// GET /api/application/locations
pub async fn index(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    if !auth.0.can("locations", ACL_READ) {
        return Err(ApiError::unauthorized_action());
    }
    let (page, per_page) = page_params(&query);
    let (locations, total) = state.db.list_locations(page, per_page).await?;
    let data = locations.iter().map(|location| location_json(location, false)).collect();
    Ok(Json(list_envelope(data, total, per_page, page)))
}

/// GET /api/application/locations/{location}
pub async fn view(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Path(location_id): Path<String>,
) -> ApiResult<Json<Value>> {
    if !auth.0.can("locations", ACL_READ) {
        return Err(ApiError::unauthorized_action());
    }
    let id: u32 = location_id
        .parse()
        .map_err(|_| ApiError::not_found("The requested location could not be found."))?;
    let location = state.db.get_location(id)
        .await?
        .ok_or_else(|| ApiError::not_found("The requested location could not be found."))?;
    Ok(Json(location_json(&location, true)))
}

/// POST /api/application/locations
pub async fn store(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Response> {
    if !auth.0.can("locations", ACL_WRITE) {
        return Err(ApiError::unauthorized_action());
    }
    let body = json_object(payload)?;
    let short = string_field(&body, "short")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::validation("The short field is required."))?;
    if short.len() > 191 {
        return Err(ApiError::validation(
            "The short must not be greater than 191 characters.",
        ));
    }
    let long = string_field(&body, "long").map(|value| value.trim().to_string());
    let location = state.db.create_location(&short, long.as_deref()).await?;
    state.cache.clear().await;
    let mut resource = location_json(&location, true);
    if let Some(map) = resource.as_object_mut() {
        map.insert(
            "meta".into(),
            json!({ "resource": format!("{}/api/application/locations/{}", state.config.app_url, location.id) }),
        );
    }
    Ok((StatusCode::CREATED, Json(resource)).into_response())
}

/// PATCH/PUT /api/application/locations/{location}
pub async fn update(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Path(location_id): Path<String>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    if !auth.0.can("locations", ACL_WRITE) {
        return Err(ApiError::unauthorized_action());
    }
    let body = json_object(payload)?;
    let id: u32 = location_id
        .parse()
        .map_err(|_| ApiError::not_found("The requested location could not be found."))?;
    let mut location = state.db.get_location(id)
        .await?
        .ok_or_else(|| ApiError::not_found("The requested location could not be found."))?;
    if let Some(short) = string_field(&body, "short") {
        if short.trim().is_empty() {
            return Err(ApiError::validation("The short field is required."));
        }
        location.short = short.trim().to_string();
    }
    if body.contains_key("long") {
        location.long = string_field(&body, "long").map(|value| value.trim().to_string());
    }
    let location = state.db.save_location(&location).await?;
    state.cache.clear().await;
    Ok(Json(location_json(&location, true)))
}

/// DELETE /api/application/locations/{location}
pub async fn delete(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Path(location_id): Path<String>,
) -> ApiResult<Response> {
    if !auth.0.can("locations", ACL_WRITE) {
        return Err(ApiError::unauthorized_action());
    }
    let id: u32 = location_id
        .parse()
        .map_err(|_| ApiError::not_found("The requested location could not be found."))?;
    let _ = state.db.get_location(id)
        .await?
        .ok_or_else(|| ApiError::not_found("The requested location could not be found."))?;
    state.db.delete_location(id)
        .await
        .map_err(|error| ApiError::conflict(format!("Unable to delete location: {error}")))?;
    state.cache.clear().await;
    Ok(StatusCode::NO_CONTENT.into_response())
}
