use crate::api::handlers::{page_params, query_filter};
use crate::auth::{ApplicationAuth, ACL_READ};
use crate::db::application::EggFilters;
use crate::error::{ApiError, ApiResult};
use crate::resources::{app_egg_variable_json, egg_json, tag_json};
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

fn include_set(query: &HashMap<String, String>) -> Option<Vec<String>> {
    let raw = query.get("include")?.trim();
    if raw.is_empty() {
        return None;
    }
    Some(
        raw.split(',')
            .map(|part| part.trim().to_string())
            .filter(|part| !part.is_empty())
            .collect(),
    )
}

async fn egg_relationships(
    state: &AppState,
    egg: &crate::models::EggRow,
    includes: Option<&[String]>,
) -> ApiResult<Value> {
    let Some(includes) = includes else {
        return Ok(json!([]));
    };
    let mut relationships = Map::new();
    for include in includes {
        match include.as_str() {
            "tags" => {
                let tags = state.db.egg_tag_rows(egg.id).await?;
                let data: Vec<Value> = tags.iter().map(|tag| tag_json(tag, json!([]))).collect();
                relationships.insert("tags".into(), json!({ "object": "list", "data": data }));
            }
            "variables" => {
                let variables = state.db.egg_variables(egg.id).await?;
                let data: Vec<Value> = variables.iter().map(app_egg_variable_json).collect();
                relationships.insert(
                    "variables".into(),
                    json!({ "object": "list", "data": data }),
                );
            }
            "config" => {
                let value = match egg.config_from {
                    Some(_) => json!({ "files": null, "startup": null, "stop": null, "logs": null }),
                    None => Value::Null,
                };
                relationships.insert("config".into(), value);
            }
            "script" => {
                let value = match egg.copy_script_from {
                    Some(_) => Value::Null,
                    None => Value::Null,
                };
                relationships.insert("script".into(), value);
            }
            "servers" => {
                relationships.insert(
                    "servers".into(),
                    json!({ "object": "list", "data": [] }),
                );
            }
            _ => {}
        }
    }
    Ok(Value::Object(relationships))
}

/// GET /api/application/eggs
pub async fn index(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    if !auth.0.can("eggs", ACL_READ) {
        return Err(ApiError::unauthorized_action());
    }
    let (page, per_page) = page_params(&query);
    let filters = EggFilters {
        name: query_filter(&query, "name"),
        tag: query_filter(&query, "tag"),
        sort: query.get("sort").cloned(),
    };
    let (eggs, total) = state.db.list_eggs(&filters, page, per_page).await?;
    let includes = include_set(&query);
    let mut data = Vec::with_capacity(eggs.len());
    for egg in &eggs {
        let relationships = egg_relationships(&state, egg, includes.as_deref()).await?;
        data.push(egg_json(egg, relationships));
    }
    Ok(Json(crate::resources::list_envelope(data, total, per_page, page)))
}

/// GET /api/application/eggs/{egg}
pub async fn view(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Path(egg_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    if !auth.0.can("eggs", ACL_READ) {
        return Err(ApiError::unauthorized_action());
    }
    let id: u32 = egg_id
        .parse()
        .map_err(|_| ApiError::not_found("The requested egg could not be found."))?;
    let egg = state
        .db
        .get_egg(id)
        .await?
        .ok_or_else(|| ApiError::not_found("The requested egg could not be found."))?;
    let includes = include_set(&query);
    let relationships = egg_relationships(&state, &egg, includes.as_deref()).await?;
    Ok(Json(egg_json(&egg, relationships)))
}
