use super::mongo::MongoDb;
use super::DbError;
use mongodb::bson::{doc, Bson, Document};
use sqlx::mysql::MySqlPool;
use sqlx::Row;

struct TableSpec {
    collection: &'static str,
    columns: &'static [&'static str],
    date_fields: &'static [&'static str],
}

const TABLES: &[TableSpec] = &[
    TableSpec {
        collection: "users",
        columns: &[
            "id", "external_id", "uuid", "username", "email", "name_first", "name_last",
            "password", "language", "root_admin", "use_totp", "avatar", "created_at",
            "updated_at",
        ],
        date_fields: &["created_at", "updated_at"],
    },
    TableSpec {
        collection: "api_keys",
        columns: &[
            "id", "user_id", "key_type", "identifier", "token", "allowed_ips", "memo",
            "last_used_at", "expires_at", "created_at", "updated_at",
            "r_servers", "r_nodes", "r_allocations", "r_users", "r_locations", "r_nests",
            "r_eggs", "r_database_hosts", "r_server_databases",
        ],
        date_fields: &["last_used_at", "expires_at", "created_at", "updated_at"],
    },
    TableSpec {
        collection: "locations",
        columns: &["id", "short", "long", "created_at", "updated_at"],
        date_fields: &["created_at", "updated_at"],
    },
    TableSpec {
        collection: "nodes",
        columns: &[
            "id", "uuid", "public", "name", "description", "location_id", "fqdn", "scheme",
            "behind_proxy", "maintenance_mode", "memory", "memory_overallocate", "disk",
            "disk_overallocate", "upload_size", "daemon_token_id", "daemon_token",
            "daemonListen", "daemonSFTP", "daemonBase", "created_at", "updated_at",
        ],
        date_fields: &["created_at", "updated_at"],
    },
    TableSpec {
        collection: "servers",
        columns: &[
            "id", "external_id", "uuid", "uuidShort", "node_id", "name", "description",
            "status", "skip_scripts", "owner_id", "memory", "swap", "disk", "io", "cpu",
            "threads", "oom_disabled", "allocation_id", "nest_id", "egg_id", "startup", "image",
            "allocation_limit", "database_limit", "backup_limit", "created_at", "updated_at",
            "installed_at",
        ],
        date_fields: &["created_at", "updated_at", "installed_at"],
    },
    TableSpec {
        collection: "eggs",
        columns: &[
            "id", "uuid", "nest_id", "author", "name", "description", "features", "docker_images",
            "file_denylist", "config_files", "config_startup", "config_logs", "config_stop",
            "config_from", "startup", "script_container", "copy_script_from", "script_entry",
            "script_is_privileged", "script_install", "created_at", "updated_at",
        ],
        date_fields: &["created_at", "updated_at"],
    },
    TableSpec {
        collection: "egg_variables",
        columns: &[
            "id", "egg_id", "name", "description", "env_variable", "default_value",
            "user_viewable", "user_editable", "rules", "sort_order", "created_at", "updated_at",
        ],
        date_fields: &["created_at", "updated_at"],
    },
    TableSpec {
        collection: "server_variables",
        columns: &["id", "server_id", "variable_id", "variable_value"],
        date_fields: &[],
    },
    TableSpec {
        collection: "allocations",
        columns: &["id", "node_id", "ip", "ip_alias", "port", "server_id", "notes"],
        date_fields: &[],
    },
    TableSpec {
        collection: "tags",
        columns: &["id", "name", "slug", "color", "legacy_nest_id", "created_at", "updated_at"],
        date_fields: &["created_at", "updated_at"],
    },
    TableSpec {
        collection: "taggables",
        columns: &["tag_id", "taggable_type", "kind", "taggable_id"],
        date_fields: &[],
    },
    TableSpec {
        collection: "subusers",
        columns: &["id", "user_id", "server_id", "permissions", "created_at", "updated_at"],
        date_fields: &["created_at", "updated_at"],
    },
    TableSpec {
        collection: "schedules",
        columns: &[
            "id", "server_id", "name", "cron_day_of_week", "cron_month", "cron_day_of_month",
            "cron_hour", "cron_minute", "is_active", "is_processing", "only_when_online",
            "last_run_at", "next_run_at", "created_at", "updated_at",
        ],
        date_fields: &["last_run_at", "next_run_at", "created_at", "updated_at"],
    },
    TableSpec {
        collection: "tasks",
        columns: &[
            "id", "schedule_id", "sequence_id", "action", "payload", "time_offset", "is_queued",
            "continue_on_failure", "created_at", "updated_at",
        ],
        date_fields: &["created_at", "updated_at"],
    },
];

fn json_object_sql(columns: &[&str]) -> String {
    let pairs: Vec<String> = columns
        .iter()
        .map(|column| format!("'{column}', `{column}`"))
        .collect();
    format!("JSON_OBJECT({})", pairs.join(", "))
}

fn id_of(value: &Bson) -> Option<i64> {
    match value {
        Bson::Int32(number) => Some(i64::from(*number)),
        Bson::Int64(number) => Some(*number),
        Bson::Double(number) => Some(*number as i64),
        _ => None,
    }
}

/// Copy all panel tables from MySQL into MongoDB collections.
/// Documents keep the same column names as the SQL tables, with `_id` equal to `id`.
pub async fn import_sql_to_mongo(
    pool: &MySqlPool,
    mongo: &MongoDb,
    log: bool,
) -> Result<(), DbError> {
    for table in TABLES {
        let sql = format!(
            "SELECT CAST({} AS CHAR) AS j FROM `{}`",
            json_object_sql(table.columns),
            table.collection
        );
        let rows = sqlx::query(&sql).fetch_all(pool).await?;
        mongo.drop_collection(table.collection).await?;

        let mut max_id: i64 = 0;
        let mut count = 0usize;
        for row in rows {
            let raw: String = row.try_get("j")?;
            let value: serde_json::Value = serde_json::from_str(&raw)
                .map_err(|error| DbError::Other(format!("invalid JSON for {}: {error}", table.collection)))?;
            let mut document: Document = mongodb::bson::to_document(&value)
                .map_err(|error| DbError::Other(format!("BSON convert for {}: {error}", table.collection)))?;

            if let Some(id) = document.get("id").and_then(id_of) {
                document.insert("_id", id);
                max_id = max_id.max(id);
            }

            mongo
                .import_document(table.collection, &mut document, table.date_fields)
                .await?;
            count += 1;
        }
        if max_id > 0 {
            mongo.set_counter(table.collection, max_id as u32).await?;
        }
        if log {
            println!("{:<18} imported {} rows", table.collection, count);
        }
    }
    Ok(())
}

/// Helper used when seeding a fresh MongoDB database without MySQL.
pub fn counter_doc(name: &str, seq: u64) -> Document {
    doc! { "_id": name, "seq": seq as i64 }
}
