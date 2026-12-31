use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Domain models (mirror the Laravel Eloquent models)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: i64,
    pub uuid: Uuid,
    pub external_id: Option<String>,
    pub username: String,
    pub email: String,
    pub name_first: Option<String>,
    pub name_last: Option<String>,
    #[serde(skip_serializing)]
    pub password: Option<String>,
    pub language: String,
    pub use_totp: bool,
    pub root_admin: bool,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, validator::Validate)]
pub struct NewUser {
    #[validate(length(min = 1, max = 191))]
    pub username: String,
    #[validate(email)]
    pub email: String,
    #[validate(length(min = 8, max = 191))]
    pub password: String,
    pub name_first: Option<String>,
    pub name_last: Option<String>,
    pub language: Option<String>,
    pub root_admin: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Server {
    pub id: i64,
    pub uuid: Uuid,
    pub uuid_short: String,
    pub external_id: Option<String>,
    pub owner_id: i64,
    pub node_id: Option<i64>,
    pub allocation_id: Option<i64>,
    pub egg_id: Option<i64>,
    pub name: String,
    pub description: Option<String>,
    pub status: String,
    pub memory: i64,
    pub swap: i64,
    pub disk: i64,
    pub io: i64,
    pub cpu: i64,
    pub threads: Option<String>,
    pub oom_disabled: bool,
    pub skip_scripts: bool,
    pub startup: String,
    pub image: String,
    pub database_limit: i64,
    pub allocation_limit: i64,
    pub backup_limit: i64,
    pub is_suspended: bool,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, validator::Validate)]
pub struct NewServer {
    #[validate(length(min = 1, max = 191))]
    pub name: String,
    pub description: Option<String>,
    pub owner_id: i64,
    pub egg_id: i64,
    #[validate(length(min = 1, max = 191))]
    pub image: String,
    pub startup: String,
    pub environment: Option<serde_json::Value>,
    pub skip_scripts: Option<bool>,
    pub oom_disabled: Option<bool>,
    pub memory: i64,
    pub swap: i64,
    pub disk: i64,
    pub io: i64,
    pub cpu: i64,
    pub threads: Option<String>,
    pub database_limit: Option<i64>,
    pub allocation_limit: Option<i64>,
    pub backup_limit: Option<i64>,
    pub allocation_id: i64,
    pub start_on_completion: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiKey {
    pub id: i64,
    pub user_id: i64,
    pub name: String,
    #[serde(skip_serializing)]
    pub token: String,
    pub key_type: String,
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, validator::Validate)]
pub struct NewApiKey {
    #[validate(length(min = 1, max = 191))]
    pub name: String,
    pub key_type: Option<String>,
}

// ---------------------------------------------------------------------------
// API response resources (mirror Laravel API Resources)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct UserResource {
    pub id: i64,
    pub uuid: String,
    pub username: String,
    pub email: String,
    pub name: Option<String>,
    pub language: String,
    pub root_admin: bool,
    pub created_at: Option<String>,
}

impl From<&User> for UserResource {
    fn from(u: &User) -> Self {
        Self {
            id: u.id,
            uuid: u.uuid.to_string(),
            username: u.username.clone(),
            email: u.email.clone(),
            name: u
                .name_first
                .as_ref()
                .zip(u.name_last.as_ref())
                .map(|(f, l)| format!("{} {}", f, l)),
            language: u.language.clone(),
            root_admin: u.root_admin,
            created_at: u.created_at.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerResource {
    pub server_owner: bool,
    pub identifier: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deprecated_uuid_short: Option<String>,
    pub server_identifier: String,
    pub internal_id: i64,
    pub uuid: String,
    pub name: String,
    pub node: Option<String>,
    pub is_node_under_maintenance: bool,
    pub upload_size: Option<i64>,
    pub sftp_details: Option<SftpDetails>,
    pub description: Option<String>,
    pub limits: ServerLimits,
    pub invocation: Option<String>,
    pub docker_image: String,
    pub egg_features: Vec<String>,
    pub egg_tags: Vec<String>,
    pub feature_limits: FeatureLimits,
    pub status: String,
    pub is_suspended: bool,
    pub is_installing: bool,
    pub is_transferring: bool,
    pub skip_scripts: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SftpDetails {
    pub ip: String,
    pub port: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerLimits {
    pub memory: i64,
    pub swap: i64,
    pub disk: i64,
    pub io: i64,
    pub cpu: i64,
    pub threads: Option<String>,
    pub oom_disabled: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FeatureLimits {
    pub databases: i64,
    pub allocations: i64,
    pub backups: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TokenResponse {
    pub access_token: String,
    pub token_type: String,
    pub expires_in: i64,
}
