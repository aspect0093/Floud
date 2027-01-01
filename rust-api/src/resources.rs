use crate::crypto::{base32_lower, uuid_bytes};
use crate::models::{
    AllocationRow, AppAllocationRow, AppEggVariableRow, EggRow, EggVariableRow, LocationRow,
    NodeRow, ScheduleRow, ServerRow, TagRow, TaskRow, UserRow,
};
use md5::{Digest as Md5Digest, Md5};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};

pub fn format_time(value: Option<DateTime<Utc>>) -> Value {
    match value {
        Some(time) => Value::String(time.format("%Y-%m-%dT%H:%M:%S+00:00").to_string()),
        None => Value::Null,
    }
}

pub fn pagination(total: u64, count: usize, per_page: u32, current_page: u32) -> Value {
    let total_pages = if total == 0 {
        1
    } else {
        total.div_ceil(u64::from(per_page.max(1)))
    };
    json!({
        "total": total,
        "count": count,
        "per_page": per_page,
        "current_page": current_page,
        "total_pages": total_pages,
        "links": {}
    })
}

pub fn list_envelope(data: Vec<Value>, total: u64, per_page: u32, current_page: u32) -> Value {
    let count = data.len();
    json!({
        "object": "list",
        "data": data,
        "meta": { "pagination": pagination(total, count, per_page, current_page) }
    })
}

pub fn user_client_resource(user: &UserRow) -> Value {
    json!({
        "object": "user",
        "attributes": {
            "id": user.id,
            "admin": user.root_admin,
            "username": user.username,
            "email": user.email,
            "first_name": user.name_first,
            "last_name": user.name_last,
            "language": user.language,
            "avatar": user.avatar_url(),
        }
    })
}

pub fn user_app_resource(user: &UserRow, include_extensions: bool) -> Value {
    let mut attributes = json!({
        "id": user.id,
        "external_id": user.external_id,
        "uuid": user.uuid,
        "username": user.username,
        "email": user.email,
        "first_name": user.name_first,
        "last_name": user.name_last,
        "language": user.language,
        "root_admin": user.root_admin,
        "2fa": user.use_totp,
        "avatar": user.avatar_url(),
        "relationships": [],
        "created_at": format_time(user.created_at),
        "updated_at": format_time(user.updated_at),
    });
    if include_extensions {
        if let Some(map) = attributes.as_object_mut() {
            map.insert("extensions".into(), json!({}));
        }
    }
    json!({ "object": "user", "attributes": attributes })
}

pub fn jwt_user_resource(user: &UserRow) -> Value {
    let name = format!(
        "{} {}",
        user.name_first.clone().unwrap_or_default(),
        user.name_last.clone().unwrap_or_default()
    )
    .trim()
    .to_string();
    json!({
        "id": user.id,
        "uuid": user.uuid,
        "username": user.username,
        "email": user.email,
        "name": name,
        "language": user.language,
        "root_admin": user.root_admin,
        "created_at": user.created_at.map(|time| time.format("%Y-%m-%dT%H:%M:%S+00:00").to_string()),
    })
}

impl UserRow {
    pub fn avatar_url(&self) -> Option<String> {
        // The panel serves avatars from extension files; no avatar column means null.
        self.avatar.clone()
    }
}

pub fn allocation_client_json(allocation: &AllocationRow, is_default: bool) -> Value {
    json!({
        "object": "allocation",
        "attributes": {
            "id": allocation.id,
            "ip": allocation.ip,
            "ip_alias": allocation.ip_alias,
            "port": allocation.port,
            "notes": allocation.notes,
            "is_default": is_default,
        }
    })
}

pub fn allocations_client_list(allocations: &[AllocationRow], default_id: u32) -> Value {
    let data: Vec<Value> = allocations
        .iter()
        .map(|allocation| allocation_client_json(allocation, allocation.id == default_id))
        .collect();
    json!({ "object": "list", "data": data })
}

pub fn variable_json(variable: &EggVariableRow) -> Value {
    json!({
        "object": "egg_variable",
        "attributes": {
            "name": variable.name,
            "description": variable.description,
            "env_variable": variable.env_variable,
            "default_value": variable.default_value,
            "server_value": variable.server_value,
            "is_editable": variable.user_editable,
            "rules": variable.rules,
        }
    })
}

pub fn variables_list(variables: &[EggVariableRow]) -> Value {
    let data: Vec<Value> = variables.iter().map(variable_json).collect();
    json!({ "object": "list", "data": data })
}

/// Mirrors `Server::startupCommand(bool $hideAllValues)`.
pub fn startup_command(
    server: &ServerRow,
    allocations: &[AllocationRow],
    variables: &[EggVariableRow],
    hide_all_values: bool,
) -> String {
    let mut command = server.startup.clone();
    let primary = allocations
        .iter()
        .find(|allocation| allocation.id == server.allocation_id)
        .or_else(|| allocations.first());

    let replacements: [(&str, String); 3] = [
        ("{{SERVER_MEMORY}}", server.memory.to_string()),
        (
            "{{SERVER_IP}}",
            primary.map(|allocation| allocation.ip.clone()).unwrap_or_default(),
        ),
        (
            "{{SERVER_PORT}}",
            primary
                .map(|allocation| allocation.port.to_string())
                .unwrap_or_default(),
        ),
    ];
    for (needle, value) in replacements {
        command = command.replace(needle, &value);
    }
    for variable in variables {
        let value = if variable.user_viewable && !hide_all_values {
            variable.value()
        } else {
            "[hidden]".to_string()
        };
        command = command.replace(&format!("{{{{{}}}}}", variable.env_variable), &value);
    }
    command
}

pub fn server_identifier(server: &ServerRow, use_new_identifiers: bool) -> (String, String) {
    let realtime = uuid_bytes(&server.uuid)
        .map(|bytes| format!("serv_{}", base32_lower(&bytes)))
        .unwrap_or_else(|| format!("serv_{}", server.uuid_short));
    let identifier = if use_new_identifiers {
        realtime.clone()
    } else {
        server.uuid_short.clone()
    };
    (identifier, realtime)
}

fn egg_features(server: &ServerRow) -> Vec<String> {
    server
        .egg_features
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(raw).ok())
        .unwrap_or_default()
}

pub struct ClientServerView<'a> {
    pub server: &'a ServerRow,
    pub user: &'a UserRow,
    pub allocations: &'a [AllocationRow],
    pub variables: &'a [EggVariableRow],
    pub egg_tags: &'a [String],
    pub user_permissions: Vec<String>,
    pub use_new_identifiers: bool,
}

pub fn server_client_resource(view: &ClientServerView<'_>) -> Value {
    let server = view.server;
    let (identifier, realtime_identifier) = server_identifier(server, view.use_new_identifiers);
    let can_read_startup = view.user_permissions.iter().any(|perm| perm == "*" || perm == "startup.read");
    let can_read_allocations = view
        .user_permissions
        .iter()
        .any(|perm| perm == "*" || perm == "allocation.read");

    let allocation_data: Vec<Value> = if can_read_allocations {
        view.allocations
            .iter()
            .map(|allocation| allocation_client_json(allocation, allocation.id == server.allocation_id))
            .collect()
    } else {
        view.allocations
            .iter()
            .filter(|allocation| allocation.id == server.allocation_id)
            .map(|allocation| {
                let mut item = allocation_client_json(allocation, true);
                if let Some(attributes) = item.get_mut("attributes").and_then(|value| value.as_object_mut()) {
                    attributes.insert("notes".into(), Value::Null);
                }
                item
            })
            .collect()
    };

    let variables_data: Value = if can_read_startup {
        json!({
            "object": "list",
            "data": view
                .variables
                .iter()
                .filter(|variable| variable.user_viewable)
                .map(variable_json)
                .collect::<Vec<_>>()
        })
    } else {
        json!({ "object": "null_resource", "attributes": Value::Null })
    };

    // Variables visible to the caller (all viewable variables are needed for the startup command).
    let invocation = startup_command(server, view.allocations, view.variables, !can_read_startup);
    let egg_tags: Vec<String> = view.egg_tags.to_vec();

    json!({
        "object": "server",
        "attributes": {
            "server_owner": view.user.id == server.owner_id,
            "identifier": identifier,
            "__deprecated_uuid_short": server.uuid_short,
            "server_identifier": realtime_identifier,
            "internal_id": server.id,
            "uuid": server.uuid,
            "name": server.name,
            "node": server.node_name,
            "is_node_under_maintenance": server.node_maintenance,
            "upload_size": server.node_upload_size,
            "sftp_details": { "ip": server.node_fqdn, "port": server.node_sftp },
            "description": server.description,
            "limits": {
                "memory": server.memory,
                "swap": server.swap,
                "disk": server.disk,
                "io": server.io,
                "cpu": server.cpu,
                "threads": server.threads,
                "oom_disabled": server.oom_disabled,
            },
            "invocation": invocation,
            "docker_image": server.image,
            "egg_features": egg_features(server),
            "egg_tags": egg_tags,
            "feature_limits": {
                "databases": server.database_limit,
                "allocations": server.allocation_limit,
                "backups": server.backup_limit,
            },
            "status": server.status,
            "is_suspended": server.is_suspended(),
            "is_installing": !server.is_installed(),
            "is_transferring": false,
            "skip_scripts": server.skip_scripts,
            "relationships": {
                "allocations": { "object": "list", "data": allocation_data },
                "variables": variables_data,
            }
        }
    })
}

pub fn server_app_resource(
    server: &ServerRow,
    environment: Value,
    include_extensions: bool,
) -> Value {
    let mut attributes = json!({
        "id": server.id,
        "external_id": server.external_id,
        "uuid": server.uuid,
        "identifier": server.uuid_short,
        "name": server.name,
        "description": server.description,
        "status": server.status,
        "suspended": server.is_suspended(),
        "limits": {
            "memory": server.memory,
            "swap": server.swap,
            "disk": server.disk,
            "io": server.io,
            "cpu": server.cpu,
            "threads": server.threads,
            "oom_disabled": server.oom_disabled,
        },
        "feature_limits": {
            "databases": server.database_limit,
            "allocations": server.allocation_limit,
            "backups": server.backup_limit,
        },
        "user": server.owner_id,
        "node": server.node_id,
        "allocation": server.allocation_id,
        "egg": server.egg_id,
        "container": {
            "startup_command": server.startup,
            "image": server.image,
            "installed": u8::from(server.is_installed()),
            "environment": environment,
            "skip_scripts": server.skip_scripts,
        },
        "relationships": [],
        "updated_at": format_time(server.updated_at),
        "created_at": format_time(server.created_at),
    });
    if include_extensions {
        if let Some(map) = attributes.as_object_mut() {
            map.insert("extensions".into(), json!({}));
        }
    }
    json!({ "object": "server", "attributes": attributes })
}

pub fn location_json(location: &LocationRow, include_extensions: bool) -> Value {
    let mut attributes = json!({
        "id": location.id,
        "short": location.short,
        "long": location.long,
        "relationships": [],
        "updated_at": format_time(location.updated_at),
        "created_at": format_time(location.created_at),
    });
    if include_extensions {
        if let Some(map) = attributes.as_object_mut() {
            map.insert("extensions".into(), json!({}));
        }
    }
    json!({ "object": "location", "attributes": attributes })
}

pub fn node_json(node: &NodeRow, include_extensions: bool) -> Value {
    let mut attributes = json!({
        "id": node.id,
        "uuid": node.uuid,
        "public": node.public,
        "name": node.name,
        "description": node.description,
        "location_id": node.location_id,
        "fqdn": node.fqdn,
        "scheme": node.scheme,
        "behind_proxy": node.behind_proxy,
        "maintenance_mode": node.maintenance_mode,
        "memory": node.memory,
        "memory_overallocate": node.memory_overallocate,
        "disk": node.disk,
        "disk_overallocate": node.disk_overallocate,
        "upload_size": node.upload_size,
        "daemon_listen": node.daemon_listen,
        "daemon_sftp": node.daemon_sftp,
        "daemon_base": node.daemon_base,
        "created_at": format_time(node.created_at),
        "updated_at": format_time(node.updated_at),
        "allocated_resources": {
            "memory": node.sum_memory,
            "disk": node.sum_disk,
        },
        "relationships": [],
    });
    if include_extensions {
        if let Some(map) = attributes.as_object_mut() {
            map.insert("extensions".into(), json!({}));
        }
    }
    json!({ "object": "node", "attributes": attributes })
}


pub fn format_time_micros(value: Option<DateTime<Utc>>) -> Value {
    match value {
        Some(time) => Value::String(time.format("%Y-%m-%dT%H:%M:%S%.6fZ").to_string()),
        None => Value::Null,
    }
}

fn parsed_json(raw: &Option<String>) -> Value {
    raw.as_deref()
        .filter(|text| !text.trim().is_empty())
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .unwrap_or(Value::Null)
}

/// Mirrors PHP `json_decode($value, true)` + `json_encode`: an empty JSON object decodes
/// to an empty PHP array, which encodes back as `[]`.
fn parsed_assoc(raw: &Option<String>) -> Value {
    match parsed_json(raw) {
        Value::Object(map) if map.is_empty() => json!([]),
        value => value,
    }
}

fn predefined_tag(slug: &str) -> Option<(&'static str, &'static str)> {
    match slug {
        "srcds" => Some(("Source Engine", "#9AA0A6")),
        "bedrock" => Some(("Minecraft: Bedrock", "#7C6F58")),
        "minecraft" => Some(("Minecraft", "#5B8731")),
        "rust" => Some(("Rust", "#CD412B")),
        "garrysmod" => Some(("Garry's Mod", "#4B6F9C")),
        "fivem" => Some(("FiveM", "#F40552")),
        "voice" => Some(("Voice Servers", "#4C6EF5")),
        _ => None,
    }
}

pub fn tag_json(tag: &TagRow, relationships: Value) -> Value {
    let predefined = predefined_tag(&tag.slug);
    let name = predefined.map(|(name, _)| name.to_string()).unwrap_or_else(|| tag.name.clone());
    let color = predefined
        .map(|(_, color)| color.to_string())
        .or_else(|| tag.color.clone());
    json!({
        "object": "tag",
        "attributes": {
            "id": tag.id,
            "name": name,
            "slug": tag.slug,
            "color": color,
            "is_predefined": predefined.is_some(),
            "legacy_nest_id": tag.legacy_nest_id,
            "relationships": relationships,
            "created_at": format_time(tag.created_at),
            "updated_at": format_time(tag.updated_at),
        }
    })
}

pub fn app_egg_variable_json(variable: &AppEggVariableRow) -> Value {
    json!({
        "object": "egg_variable",
        "attributes": {
            "id": variable.id,
            "egg_id": variable.egg_id,
            "name": variable.name,
            "description": variable.description,
            "env_variable": variable.env_variable,
            "default_value": variable.default_value,
            "user_viewable": variable.user_viewable,
            "user_editable": variable.user_editable,
            "rules": variable.rules,
            "sort_order": variable.sort_order,
            "created_at": format_time_micros(variable.created_at),
            "updated_at": format_time_micros(variable.updated_at),
        }
    })
}

pub fn egg_json(egg: &EggRow, relationships: Value) -> Value {
    let docker_images = parsed_json(&egg.docker_images);
    let docker_images = if docker_images.is_object() {
        docker_images
    } else {
        json!({})
    };
    let docker_image = docker_images
        .as_object()
        .and_then(|map| map.values().next())
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    let mut files = parsed_json(&egg.config_files);
    if files.is_null() || files.as_array().map(|list| list.is_empty()).unwrap_or(false) {
        files = json!({});
    }
    let file_denylist = parsed_json(&egg.file_denylist);
    json!({
        "object": "egg",
        "attributes": {
            "id": egg.id,
            "uuid": egg.uuid,
            "name": egg.name,
            "author": egg.author,
            "description": egg.description,
            "docker_image": docker_image,
            "docker_images": docker_images,
            "config": {
                "files": files,
                "startup": parsed_assoc(&egg.config_startup),
                "stop": egg.config_stop,
                "logs": parsed_assoc(&egg.config_logs),
                "file_denylist": file_denylist,
                "extends": egg.config_from,
            },
            "startup": egg.startup,
            "script": {
                "privileged": egg.script_is_privileged,
                "install": egg.script_install,
                "entry": egg.script_entry,
                "container": egg.script_container,
                "extends": egg.copy_script_from,
            },
            "relationships": relationships,
            "created_at": format_time(egg.created_at),
            "updated_at": format_time(egg.updated_at),
        }
    })
}

pub fn app_allocation_json(row: &AppAllocationRow) -> Value {
    json!({
        "object": "allocation",
        "attributes": {
            "id": row.id,
            "ip": row.ip,
            "alias": row.ip_alias,
            "port": row.port,
            "notes": row.notes,
            "assigned": row.server_id.is_some(),
        }
    })
}

pub fn task_json(task: &TaskRow) -> Value {
    json!({
        "object": "schedule_task",
        "attributes": {
            "id": task.id,
            "sequence_id": task.sequence_id,
            "action": task.action,
            "payload": task.payload,
            "time_offset": task.time_offset,
            "is_queued": task.is_queued,
            "continue_on_failure": task.continue_on_failure,
            "created_at": format_time(task.created_at),
            "updated_at": format_time(task.updated_at),
        }
    })
}

pub fn schedule_json(schedule: &ScheduleRow, tasks: &[TaskRow]) -> Value {
    let task_data: Vec<Value> = tasks.iter().map(task_json).collect();
    json!({
        "object": "server_schedule",
        "attributes": {
            "id": schedule.id,
            "name": schedule.name,
            "cron": {
                "day_of_week": schedule.cron_day_of_week,
                "day_of_month": schedule.cron_day_of_month,
                "month": schedule.cron_month,
                "hour": schedule.cron_hour,
                "minute": schedule.cron_minute,
            },
            "is_active": schedule.is_active,
            "is_processing": schedule.is_processing,
            "only_when_online": schedule.only_when_online,
            "last_run_at": format_time(schedule.last_run_at),
            "next_run_at": format_time(schedule.next_run_at),
            "created_at": format_time(schedule.created_at),
            "updated_at": format_time(schedule.updated_at),
            "relationships": {
                "tasks": {
                    "object": "list",
                    "data": task_data,
                }
            }
        }
    })
}

pub fn client_subuser_json(user: &UserRow, permissions: &[String]) -> Value {
    let identifier = uuid_bytes(&user.uuid)
        .map(|bytes| format!("user_{}", base32_lower(&bytes)))
        .unwrap_or_else(|| format!("user_{}", user.uuid));
    let avatar = user.avatar_url();
    let image = avatar.clone().unwrap_or_else(|| {
        let email = user.email.to_lowercase();
        let hash = format!("{:x}", Md5::digest(email.as_bytes()));
        format!("https://gravatar.com/avatar/{hash}")
    });
    json!({
        "object": "server_subuser",
        "attributes": {
            "uuid": user.uuid,
            "identifier": identifier,
            "username": user.username,
            "email": user.email,
            "image": image,
            "avatar": avatar,
            "2fa_enabled": user.use_totp,
            "created_at": format_time(user.created_at),
            "permissions": permissions,
        }
    })
}
