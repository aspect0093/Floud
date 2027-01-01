use crate::api::handlers::{page_params, query_filter};
use crate::auth::{ApplicationAuth, ACL_READ};
use crate::db::application::TagFilters;
use crate::error::{ApiError, ApiResult};
use crate::resources::{egg_json, tag_json};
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

async fn tag_relationships(
    state: &AppState,
    auth: &ApplicationAuth,
    tag: &crate::models::TagRow,
    includes: Option<&[String]>,
) -> ApiResult<Value> {
    let Some(includes) = includes else {
        return Ok(json!([]));
    };
    let mut relationships = Map::new();
    for include in includes {
        match include.as_str() {
            "eggs" => {
                let items = if auth.0.can("eggs", ACL_READ) {
                    let eggs = state.db.tag_eggs(tag.id).await?;
                    let data: Vec<Value> = eggs.iter().map(|egg| egg_json(egg, json!([]))).collect();
                    json!({ "object": "list", "data": data })
                } else {
                    Value::Null
                };
                relationships.insert("eggs".into(), items);
            }
            "nodes" => {
                let items = if auth.0.can("nodes", ACL_READ) {
                    let nodes = state.db.tag_nodes(tag.id).await?;
                    let data: Vec<Value> = nodes
                        .iter()
                        .map(|node| crate::resources::node_json(node, false))
                        .collect();
                    json!({ "object": "list", "data": data })
                } else {
                    Value::Null
                };
                relationships.insert("nodes".into(), items);
            }
            _ => {}
        }
    }
    Ok(Value::Object(relationships))
}

/// GET /api/application/tags
pub async fn index(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    if !auth.0.can("eggs", ACL_READ) {
        return Err(ApiError::unauthorized_action());
    }
    let (page, per_page) = page_params(&query);
    let filters = TagFilters {
        name: query_filter(&query, "name"),
        slug: query_filter(&query, "slug"),
        legacy_nest_id: query
            .get("filter[legacy_nest_id]")
            .cloned()
            .filter(|value| !value.is_empty()),
        sort: query.get("sort").cloned(),
    };
    let (tags, total) = state.db.list_tags(&filters, page, per_page).await?;
    let includes = include_set(&query);
    let mut data = Vec::with_capacity(tags.len());
    for tag in &tags {
        let relationships = tag_relationships(&state, &auth, tag, includes.as_deref()).await?;
        data.push(tag_json(tag, relationships));
    }
    Ok(Json(crate::resources::list_envelope(data, total, per_page, page)))
}

/// GET /api/application/tags/{tag}
pub async fn view(
    State(state): State<AppState>,
    auth: ApplicationAuth,
    Path(tag_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    if !auth.0.can("eggs", ACL_READ) {
        return Err(ApiError::unauthorized_action());
    }
    let id: u32 = tag_id
        .parse()
        .map_err(|_| ApiError::not_found("The requested tag could not be found."))?;
    let tag = state
        .db
        .get_tag(id)
        .await?
        .ok_or_else(|| ApiError::not_found("The requested tag could not be found."))?;
    let includes = include_set(&query);
    let relationships = tag_relationships(&state, &auth, &tag, includes.as_deref()).await?;
    Ok(Json(tag_json(&tag, relationships)))
}
