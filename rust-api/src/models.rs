use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::mysql::MySqlRow;
use sqlx::Row;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRow {
    pub id: u32,
    pub external_id: Option<String>,
    pub uuid: String,
    pub username: String,
    pub email: String,
    pub name_first: Option<String>,
    pub name_last: Option<String>,
    pub password: String,
    pub language: String,
    pub root_admin: bool,
    pub use_totp: bool,
    pub totp_secret: Option<String>,
    pub avatar: Option<String>,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl UserRow {
    pub fn from_row(row: &MySqlRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            external_id: row.try_get("external_id")?,
            uuid: row.try_get("uuid")?,
            username: row.try_get("username")?,
            email: row.try_get("email")?,
            name_first: row.try_get("name_first")?,
            name_last: row.try_get("name_last")?,
            password: row.try_get("password")?,
            language: row.try_get("language")?,
            root_admin: row.try_get::<u8, _>("root_admin")? != 0,
            use_totp: row.try_get::<u8, _>("use_totp")? != 0,
            totp_secret: row.try_get("totp_secret").ok(),
            avatar: row.try_get("avatar")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiKeyRow {
    pub id: u32,
    pub user_id: u32,
    pub key_type: u8,
    pub identifier: Option<String>,
    pub token: String,
    pub allowed_ips: Option<String>,
    #[serde(default)]
    pub memo: Option<String>,
    #[serde(default)]
    pub last_used_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub created_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub r_servers: u8,
    pub r_nodes: u8,
    pub r_allocations: u8,
    pub r_users: u8,
    pub r_locations: u8,
    pub r_nests: u8,
    pub r_eggs: u8,
    pub r_database_hosts: u8,
    pub r_server_databases: u8,
}

impl ApiKeyRow {
    pub fn from_row(row: &MySqlRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            user_id: row.try_get("user_id")?,
            key_type: row.try_get("key_type")?,
            identifier: row.try_get("identifier")?,
            token: row.try_get("token")?,
            allowed_ips: row.try_get("allowed_ips")?,
            memo: row.try_get("memo")?,
            last_used_at: row.try_get("last_used_at")?,
            created_at: row.try_get("created_at")?,
            expires_at: row.try_get("expires_at")?,
            r_servers: row.try_get("r_servers")?,
            r_nodes: row.try_get("r_nodes")?,
            r_allocations: row.try_get("r_allocations")?,
            r_users: row.try_get("r_users")?,
            r_locations: row.try_get("r_locations")?,
            r_nests: row.try_get("r_nests")?,
            r_eggs: row.try_get("r_eggs")?,
            r_database_hosts: row.try_get("r_database_hosts")?,
            r_server_databases: row.try_get("r_server_databases")?,
        })
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ServerRow {
    pub id: u32,
    pub external_id: Option<String>,
    pub uuid: String,
    pub uuid_short: String,
    pub node_id: u32,
    pub name: String,
    pub description: String,
    pub status: Option<String>,
    pub skip_scripts: bool,
    pub owner_id: u32,
    pub memory: u32,
    pub swap: i32,
    pub disk: u32,
    pub io: u32,
    pub cpu: u32,
    pub threads: Option<String>,
    pub oom_disabled: bool,
    pub allocation_id: u32,
    pub egg_id: u32,
    pub startup: String,
    pub image: String,
    pub allocation_limit: Option<u32>,
    pub database_limit: Option<u32>,
    pub backup_limit: u32,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
    pub installed_at: Option<DateTime<Utc>>,
    // Joined node fields.
    pub node_name: String,
    pub node_fqdn: String,
    pub node_scheme: String,
    pub node_listen: u16,
    pub node_sftp: u16,
    pub node_upload_size: u32,
    pub node_maintenance: bool,
    pub node_daemon_token_id: String,
    pub node_daemon_token: String,
    pub node_location_id: u32,
    // Egg fields.
    pub egg_features: Option<String>,
}

pub const SERVER_COLUMNS: &str = "s.id, s.external_id, s.uuid, s.uuidShort, s.node_id, s.name, s.description, \
    s.status, s.skip_scripts, s.owner_id, s.memory, s.swap, s.disk, s.io, s.cpu, s.threads, s.oom_disabled, \
    s.allocation_id, s.egg_id, s.startup, s.image, s.allocation_limit, s.database_limit, s.backup_limit, \
    s.created_at, s.updated_at, s.installed_at, n.name AS node_name, n.fqdn AS node_fqdn, \
    n.scheme AS node_scheme, n.daemonListen AS node_listen, n.daemonSFTP AS node_sftp, \
    n.upload_size AS node_upload_size, n.maintenance_mode AS node_maintenance, \
    n.daemon_token_id AS node_daemon_token_id, n.daemon_token AS node_daemon_token, \
    n.location_id AS node_location_id, CAST(e.features AS CHAR) AS egg_features";

pub const SERVER_FROM: &str =
    "FROM servers s JOIN nodes n ON n.id = s.node_id LEFT JOIN eggs e ON e.id = s.egg_id";

impl ServerRow {
    pub fn from_row(row: &MySqlRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            external_id: row.try_get("external_id")?,
            uuid: row.try_get("uuid")?,
            uuid_short: row.try_get("uuidShort")?,
            node_id: row.try_get("node_id")?,
            name: row.try_get("name")?,
            description: row.try_get("description")?,
            status: row.try_get("status")?,
            skip_scripts: row.try_get::<i8, _>("skip_scripts")? != 0,
            owner_id: row.try_get("owner_id")?,
            memory: row.try_get("memory")?,
            swap: row.try_get("swap")?,
            disk: row.try_get("disk")?,
            io: row.try_get("io")?,
            cpu: row.try_get("cpu")?,
            threads: row.try_get("threads")?,
            oom_disabled: row.try_get::<u8, _>("oom_disabled")? != 0,
            allocation_id: row.try_get("allocation_id")?,
            egg_id: row.try_get("egg_id")?,
            startup: row.try_get("startup")?,
            image: row.try_get("image")?,
            allocation_limit: row.try_get("allocation_limit")?,
            database_limit: row.try_get("database_limit")?,
            backup_limit: row.try_get("backup_limit")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
            installed_at: row.try_get("installed_at")?,
            node_name: row.try_get("node_name")?,
            node_fqdn: row.try_get("node_fqdn")?,
            node_scheme: row.try_get("node_scheme")?,
            node_listen: row.try_get("node_listen")?,
            node_sftp: row.try_get("node_sftp")?,
            node_upload_size: row.try_get("node_upload_size")?,
            node_maintenance: row.try_get::<i8, _>("node_maintenance")? != 0,
            node_daemon_token_id: row.try_get("node_daemon_token_id")?,
            node_daemon_token: row.try_get("node_daemon_token")?,
            node_location_id: row.try_get("node_location_id")?,
            egg_features: row.try_get("egg_features")?,
        })
    }

    pub fn is_suspended(&self) -> bool {
        self.status.as_deref() == Some("suspended")
    }

    pub fn is_installed(&self) -> bool {
        !matches!(
            self.status.as_deref(),
            Some("installing") | Some("install_failed")
        )
    }
}

#[derive(Debug, Clone)]
pub struct AllocationRow {
    pub id: u32,
    pub ip: String,
    pub ip_alias: Option<String>,
    pub port: u16,
    pub notes: Option<String>,
}

impl AllocationRow {
    pub fn from_row(row: &MySqlRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            ip: row.try_get("ip")?,
            ip_alias: row.try_get("ip_alias")?,
            port: row.try_get("port")?,
            notes: row.try_get("notes")?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct EggVariableRow {
    pub id: u32,
    pub name: String,
    pub description: String,
    pub env_variable: String,
    pub default_value: String,
    pub user_viewable: bool,
    pub user_editable: bool,
    pub rules: String,
    pub server_value: Option<String>,
}

impl EggVariableRow {
    pub fn from_row(row: &MySqlRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            description: row.try_get("description")?,
            env_variable: row.try_get("env_variable")?,
            default_value: row.try_get("default_value")?,
            user_viewable: row.try_get::<u8, _>("user_viewable")? != 0,
            user_editable: row.try_get::<u8, _>("user_editable")? != 0,
            rules: row.try_get("rules")?,
            server_value: row.try_get("server_value")?,
        })
    }

    pub fn value(&self) -> String {
        self.server_value
            .clone()
            .unwrap_or_else(|| self.default_value.clone())
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LocationRow {
    pub id: u32,
    pub short: String,
    pub long: Option<String>,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl LocationRow {
    pub fn from_row(row: &MySqlRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            short: row.try_get("short")?,
            long: row.try_get("long")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NodeRow {
    pub id: u32,
    pub uuid: String,
    pub public: bool,
    pub name: String,
    pub description: Option<String>,
    pub location_id: u32,
    pub fqdn: String,
    pub scheme: String,
    pub behind_proxy: bool,
    pub maintenance_mode: bool,
    pub memory: u32,
    pub memory_overallocate: i32,
    pub disk: u32,
    pub disk_overallocate: i32,
    pub upload_size: u32,
    pub daemon_listen: u16,
    pub daemon_sftp: u16,
    pub daemon_base: String,
    pub daemon_token_id: String,
    pub daemon_token: String,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
    pub sum_memory: u64,
    pub sum_disk: u64,
}

impl NodeRow {
    pub fn from_row(row: &MySqlRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            uuid: row.try_get("uuid")?,
            public: row.try_get::<u16, _>("public")? != 0,
            name: row.try_get("name")?,
            description: row.try_get("description")?,
            location_id: row.try_get("location_id")?,
            fqdn: row.try_get("fqdn")?,
            scheme: row.try_get("scheme")?,
            behind_proxy: row.try_get::<i8, _>("behind_proxy")? != 0,
            maintenance_mode: row.try_get::<i8, _>("maintenance_mode")? != 0,
            memory: row.try_get("memory")?,
            memory_overallocate: row.try_get("memory_overallocate")?,
            disk: row.try_get("disk")?,
            disk_overallocate: row.try_get("disk_overallocate")?,
            upload_size: row.try_get("upload_size")?,
            daemon_listen: row.try_get("daemonListen")?,
            daemon_sftp: row.try_get("daemonSFTP")?,
            daemon_base: row.try_get("daemonBase")?,
            daemon_token_id: row.try_get("daemon_token_id")?,
            daemon_token: row.try_get("daemon_token")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
            sum_memory: row.try_get::<Option<u64>, _>("sum_memory")?.unwrap_or(0),
            sum_disk: row.try_get::<Option<u64>, _>("sum_disk")?.unwrap_or(0),
        })
    }
}


#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EggRow {
    pub id: u32,
    pub uuid: String,
    pub nest_id: Option<u32>,
    pub author: String,
    pub name: String,
    pub description: Option<String>,
    pub docker_images: Option<String>,
    pub file_denylist: Option<String>,
    pub config_files: Option<String>,
    pub config_startup: Option<String>,
    pub config_logs: Option<String>,
    pub config_stop: Option<String>,
    pub config_from: Option<u32>,
    pub startup: String,
    pub script_container: String,
    pub copy_script_from: Option<u32>,
    pub script_entry: String,
    pub script_is_privileged: bool,
    pub script_install: Option<String>,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl EggRow {
    pub fn from_row(row: &MySqlRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            uuid: row.try_get("uuid")?,
            nest_id: row.try_get("nest_id")?,
            author: row.try_get("author")?,
            name: row.try_get("name")?,
            description: row.try_get("description")?,
            docker_images: row.try_get("docker_images")?,
            file_denylist: row.try_get("file_denylist")?,
            config_files: row.try_get("config_files")?,
            config_startup: row.try_get("config_startup")?,
            config_logs: row.try_get("config_logs")?,
            config_stop: row.try_get("config_stop")?,
            config_from: row.try_get("config_from")?,
            startup: row.try_get("startup")?,
            script_container: row.try_get("script_container")?,
            copy_script_from: row.try_get("copy_script_from")?,
            script_entry: row.try_get("script_entry")?,
            script_is_privileged: row.try_get::<i8, _>("script_is_privileged")? != 0,
            script_install: row.try_get("script_install")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct AppEggVariableRow {
    pub id: u32,
    pub egg_id: u32,
    pub name: String,
    pub description: String,
    pub env_variable: String,
    pub default_value: String,
    pub user_viewable: bool,
    pub user_editable: bool,
    pub rules: String,
    pub sort_order: Option<i32>,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl AppEggVariableRow {
    pub fn from_row(row: &MySqlRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            egg_id: row.try_get("egg_id")?,
            name: row.try_get("name")?,
            description: row.try_get("description")?,
            env_variable: row.try_get("env_variable")?,
            default_value: row.try_get("default_value")?,
            user_viewable: row.try_get::<u8, _>("user_viewable")? != 0,
            user_editable: row.try_get::<u8, _>("user_editable")? != 0,
            rules: row.try_get("rules")?,
            sort_order: row.try_get("sort_order")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TagRow {
    pub id: u32,
    pub name: String,
    pub slug: String,
    pub color: Option<String>,
    pub legacy_nest_id: Option<u32>,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl TagRow {
    pub fn from_row(row: &MySqlRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            slug: row.try_get("slug")?,
            color: row.try_get("color")?,
            legacy_nest_id: row.try_get("legacy_nest_id")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AppAllocationRow {
    pub id: u32,
    pub ip: String,
    pub ip_alias: Option<String>,
    pub port: u16,
    pub notes: Option<String>,
    pub server_id: Option<u32>,
}

impl AppAllocationRow {
    pub fn from_row(row: &MySqlRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            ip: row.try_get("ip")?,
            ip_alias: row.try_get("ip_alias")?,
            port: row.try_get("port")?,
            notes: row.try_get("notes")?,
            server_id: row.try_get("server_id")?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct ScheduleRow {
    pub id: u32,
    pub server_id: u32,
    pub name: String,
    pub cron_day_of_week: String,
    pub cron_month: String,
    pub cron_day_of_month: String,
    pub cron_hour: String,
    pub cron_minute: String,
    pub is_active: bool,
    pub is_processing: bool,
    pub only_when_online: bool,
    pub last_run_at: Option<DateTime<Utc>>,
    pub next_run_at: Option<DateTime<Utc>>,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl ScheduleRow {
    pub fn from_row(row: &MySqlRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            server_id: row.try_get("server_id")?,
            name: row.try_get("name")?,
            cron_day_of_week: row.try_get("cron_day_of_week")?,
            cron_month: row.try_get("cron_month")?,
            cron_day_of_month: row.try_get("cron_day_of_month")?,
            cron_hour: row.try_get("cron_hour")?,
            cron_minute: row.try_get("cron_minute")?,
            is_active: row.try_get::<i8, _>("is_active")? != 0,
            is_processing: row.try_get::<i8, _>("is_processing")? != 0,
            only_when_online: row.try_get::<u8, _>("only_when_online")? != 0,
            last_run_at: row.try_get("last_run_at")?,
            next_run_at: row.try_get("next_run_at")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct TaskRow {
    pub id: u32,
    pub schedule_id: u32,
    pub sequence_id: u32,
    pub action: String,
    pub payload: String,
    pub time_offset: u32,
    pub is_queued: bool,
    pub continue_on_failure: bool,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl TaskRow {
    pub fn from_row(row: &MySqlRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            schedule_id: row.try_get("schedule_id")?,
            sequence_id: row.try_get("sequence_id")?,
            action: row.try_get("action")?,
            payload: row.try_get("payload")?,
            time_offset: row.try_get("time_offset")?,
            is_queued: row.try_get::<i8, _>("is_queued")? != 0,
            continue_on_failure: row.try_get::<u8, _>("continue_on_failure")? != 0,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct SubuserRow {
    pub user: UserRow,
    pub permissions: Vec<String>,
}


pub struct ServerDatabaseRow {
    pub id: u32,
    pub server_id: u32,
    pub database_host_id: u32,
    pub database: String,
    pub username: String,
    pub remote: String,
    pub password: String,
    pub max_connections: i32,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl ServerDatabaseRow {
    pub fn from_row(row: &MySqlRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(Self {
            id: row.try_get("id")?,
            server_id: row.try_get("server_id")?,
            database_host_id: row.try_get("database_host_id")?,
            database: row.try_get("database")?,
            username: row.try_get("username")?,
            remote: row.try_get("remote")?,
            password: row.try_get("password")?,
            max_connections: row.try_get("max_connections").unwrap_or(0),
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct BackupRow {
    pub id: i64,
    pub server_id: u32,
    pub uuid: String,
    pub upload_id: Option<String>,
    pub name: String,
    pub ignored_files: String,
    pub disk: String,
    pub checksum: Option<String>,
    pub bytes: i64,
    pub is_successful: bool,
    pub is_locked: bool,
    pub completed_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

impl BackupRow {
    pub fn from_row(row: &MySqlRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            server_id: row.try_get("server_id")?,
            uuid: row.try_get("uuid")?,
            upload_id: row.try_get("upload_id").ok(),
            name: row.try_get("name")?,
            ignored_files: row.try_get("ignored_files")?,
            disk: row.try_get("disk")?,
            checksum: row.try_get("checksum").ok(),
            bytes: row.try_get("bytes")?,
            is_successful: row.try_get::<u8, _>("is_successful").unwrap_or(0) != 0,
            is_locked: row.try_get::<u8, _>("is_locked").unwrap_or(0) != 0,
            completed_at: row.try_get("completed_at").ok(),
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
            deleted_at: row.try_get("deleted_at").ok(),
        })
    }
}

#[derive(Debug, Clone)]
pub struct SshKeyRow {
    pub id: u32,
    pub user_id: u32,
    pub name: String,
    pub fingerprint: String,
    pub public_key: String,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

impl SshKeyRow {
    pub fn from_row(row: &MySqlRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            user_id: row.try_get("user_id")?,
            name: row.try_get("name")?,
            fingerprint: row.try_get("fingerprint")?,
            public_key: row.try_get("public_key")?,
            created_at: row.try_get("created_at").ok(),
            updated_at: row.try_get("updated_at").ok(),
        })
    }
}

#[derive(Debug, Clone)]
pub struct ServerTransferRow {
    pub id: u32,
    pub server_id: u32,
    pub successful: Option<bool>,
    pub old_node: u32,
    pub new_node: u32,
    pub old_allocation: u32,
    pub new_allocation: u32,
    pub old_additional_allocations: Option<String>,
    pub new_additional_allocations: Option<String>,
}

impl ServerTransferRow {
    pub fn from_row(row: &sqlx::mysql::MySqlRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(Self {
            id: row.try_get("id")?,
            server_id: row.try_get("server_id")?,
            successful: row.try_get::<Option<i8>, _>("successful").ok().flatten().map(|v| v != 0),
            old_node: row.try_get("old_node")?,
            new_node: row.try_get("new_node")?,
            old_allocation: row.try_get("old_allocation")?,
            new_allocation: row.try_get("new_allocation")?,
            old_additional_allocations: row.try_get("old_additional_allocations").ok(),
            new_additional_allocations: row.try_get("new_additional_allocations").ok(),
        })
    }
}

pub struct ActivityLogRow {
    pub id: i64,
    pub batch: Option<String>,
    pub event: String,
    pub ip: String,
    pub description: Option<String>,
    pub properties: String,
    pub timestamp: String,
    pub api_key_id: Option<i64>,
    pub actor_id: Option<u32>,
}
