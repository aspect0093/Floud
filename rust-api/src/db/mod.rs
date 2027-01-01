pub mod accounts;
pub mod application;
pub mod client;
pub mod locations;
pub mod migrate;
pub mod mongo;
pub mod nodes;
pub mod servers;
pub mod users;

use crate::config::{Config, DbBackend};
use crate::models::{
    ActivityLogRow, AllocationRow, ApiKeyRow, AppAllocationRow, AppEggVariableRow, BackupRow, EggRow, EggVariableRow,
    LocationRow, NodeRow, ScheduleRow, ServerRow, ServerTransferRow, SshKeyRow, SubuserRow, TagRow, TaskRow, UserRow,
};
use sqlx::mysql::{MySqlPool, MySqlPoolOptions};

/// Errors from either database backend.
#[derive(Debug)]
pub enum DbError {
    Sql(sqlx::Error),
    Mongo(mongodb::error::Error),
    Other(String),
}

impl std::fmt::Display for DbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DbError::Sql(error) => write!(f, "{error}"),
            DbError::Mongo(error) => write!(f, "{error}"),
            DbError::Other(message) => write!(f, "{message}"),
        }
    }
}

impl From<sqlx::Error> for DbError {
    fn from(error: sqlx::Error) -> Self {
        DbError::Sql(error)
    }
}

impl From<mongodb::error::Error> for DbError {
    fn from(error: mongodb::error::Error) -> Self {
        DbError::Mongo(error)
    }
}

/// Active storage backend. Chosen at startup with `DATABASE_DRIVER=sql|mongo`.
#[derive(Clone)]
pub enum Database {
    Sql(MySqlPool),
    Mongo(mongo::MongoDb),
}

impl Database {
    pub async fn connect(config: &Config) -> Result<Self, String> {
        match config.db_backend {
            DbBackend::Mongo => {
                let mongo = mongo::MongoDb::connect(&config.database_url).await?;
                Ok(Database::Mongo(mongo))
            }
            DbBackend::Sql => {
                let pool = MySqlPoolOptions::new()
                    .max_connections(config.db_pool_size)
                    .connect(&config.database_url)
                    .await
                    .map_err(|error| error.to_string())?;
                Ok(Database::Sql(pool))
            }
        }
    }

    pub fn backend_name(&self) -> &'static str {
        match self {
            Database::Sql(_) => "mysql",
            Database::Mongo(_) => "mongodb",
        }
    }

    /// Create auth storage (token table / index) when missing. Safe to call on every start.
    pub async fn ensure_auth_storage(&self) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => {
                accounts::ensure_tables(pool).await?;
                Ok(())
            }
            Database::Mongo(mongo) => mongo.ensure_auth_storage().await,
        }
    }

    // ---- Opaque user tokens ----

    pub async fn create_user_token(
        &self,
        user_id: u32,
        token_hash: &str,
        expires_at: chrono::DateTime<chrono::Utc>,
    ) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(accounts::create_user_token(pool, user_id, token_hash, expires_at).await?),
            Database::Mongo(mongo) => mongo.create_user_token(user_id, token_hash, expires_at).await,
        }
    }

    pub async fn find_user_id_by_token_hash(&self, token_hash: &str) -> Result<Option<u32>, DbError> {
        match self {
            Database::Sql(pool) => Ok(accounts::find_user_id_by_token_hash(pool, token_hash).await?),
            Database::Mongo(mongo) => mongo.find_user_id_by_token_hash(token_hash).await,
        }
    }

    pub async fn delete_user_token(&self, token_hash: &str) -> Result<bool, DbError> {
        match self {
            Database::Sql(pool) => Ok(accounts::delete_user_token(pool, token_hash).await?),
            Database::Mongo(mongo) => mongo.delete_user_token(token_hash).await,
        }
    }

    // ---- API keys ----

    pub async fn list_account_api_keys(&self, user_id: u32) -> Result<Vec<ApiKeyRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(accounts::list_account_api_keys(pool, user_id).await?),
            Database::Mongo(mongo) => mongo.list_account_api_keys(user_id).await,
        }
    }

    pub async fn count_account_api_keys(&self, user_id: u32) -> Result<u64, DbError> {
        match self {
            Database::Sql(pool) => Ok(accounts::count_account_api_keys(pool, user_id).await?),
            Database::Mongo(mongo) => mongo.count_account_api_keys(user_id).await,
        }
    }

    pub async fn insert_account_api_key(
        &self,
        user_id: u32,
        identifier: &str,
        encrypted_token: &str,
        memo: &str,
        allowed_ips: Option<&str>,
    ) -> Result<ApiKeyRow, DbError> {
        match self {
            Database::Sql(pool) => Ok(accounts::insert_account_api_key(
                pool,
                user_id,
                identifier,
                encrypted_token,
                memo,
                allowed_ips,
            )
            .await?),
            Database::Mongo(mongo) => {
                mongo
                    .insert_account_api_key(user_id, identifier, encrypted_token, memo, allowed_ips)
                    .await
            }
        }
    }

    pub async fn delete_account_api_key(&self, user_id: u32, identifier: &str) -> Result<bool, DbError> {
        match self {
            Database::Sql(pool) => Ok(accounts::delete_account_api_key(pool, user_id, identifier).await?),
            Database::Mongo(mongo) => mongo.delete_account_api_key(user_id, identifier).await,
        }
    }

    pub async fn get_api_key_by_identifier(
        &self,
        identifier: &str,
    ) -> Result<Option<ApiKeyRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(auth_sql::get_api_key_by_identifier(pool, identifier).await?),
            Database::Mongo(mongo) => mongo.get_api_key_by_identifier(identifier).await,
        }
    }

    // ---- Users ----

    pub async fn get_user_by_id(&self, id: u32) -> Result<Option<UserRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(users::get_user_by_id(pool, id).await?),
            Database::Mongo(mongo) => mongo.get_user_by_id(id).await,
        }
    }

    pub async fn get_user_by_email(&self, email: &str) -> Result<Option<UserRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(users::get_user_by_email(pool, email).await?),
            Database::Mongo(mongo) => mongo.get_user_by_email(email).await,
        }
    }

    pub async fn get_user_by_login(&self, login: &str) -> Result<Option<UserRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(users::get_user_by_login(pool, login).await?),
            Database::Mongo(mongo) => mongo.get_user_by_login(login).await,
        }
    }

    pub async fn create_user(&self, input: &users::NewUser) -> Result<UserRow, DbError> {
        match self {
            Database::Sql(pool) => Ok(users::create_user(pool, input).await?),
            Database::Mongo(mongo) => mongo.create_user(input).await,
        }
    }

    pub async fn save_user(&self, user: &UserRow) -> Result<UserRow, DbError> {
        match self {
            Database::Sql(pool) => Ok(users::save_user(pool, user).await?),
            Database::Mongo(mongo) => mongo.save_user(user).await,
        }
    }

    pub async fn delete_user(&self, id: u32) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(users::delete_user(pool, id).await?),
            Database::Mongo(mongo) => mongo.delete_user(id).await,
        }
    }

    pub async fn email_exists(&self, email: &str, ignore_id: Option<u32>) -> Result<bool, DbError> {
        match self {
            Database::Sql(pool) => Ok(users::email_exists(pool, email, ignore_id).await?),
            Database::Mongo(mongo) => mongo.email_exists(email, ignore_id).await,
        }
    }

    pub async fn username_exists(
        &self,
        username: &str,
        ignore_id: Option<u32>,
    ) -> Result<bool, DbError> {
        match self {
            Database::Sql(pool) => Ok(users::username_exists(pool, username, ignore_id).await?),
            Database::Mongo(mongo) => mongo.username_exists(username, ignore_id).await,
        }
    }

    pub async fn external_id_exists(
        &self,
        external_id: &str,
        ignore_id: Option<u32>,
    ) -> Result<bool, DbError> {
        match self {
            Database::Sql(pool) => Ok(users::external_id_exists(pool, external_id, ignore_id).await?),
            Database::Mongo(mongo) => mongo.external_id_exists(external_id, ignore_id).await,
        }
    }

    pub async fn list_users(
        &self,
        filters: &users::UserFilters,
    ) -> Result<(Vec<UserRow>, u64), DbError> {
        match self {
            Database::Sql(pool) => Ok(users::list_users(pool, filters).await?),
            Database::Mongo(mongo) => mongo.list_users(filters).await,
        }
    }

    // ---- Servers ----

    pub async fn list_client_servers(
        &self,
        user_id: u32,
        root_admin: bool,
        filters: &servers::ClientServerFilters,
    ) -> Result<(Vec<ServerRow>, u64), DbError> {
        match self {
            Database::Sql(pool) => {
                Ok(servers::list_client_servers(pool, user_id, root_admin, filters).await?)
            }
            Database::Mongo(mongo) => {
                mongo
                    .list_client_servers(user_id, root_admin, filters)
                    .await
            }
        }
    }

    pub async fn list_app_servers(
        &self,
        filters: &servers::AppServerFilters,
    ) -> Result<(Vec<ServerRow>, u64), DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::list_app_servers(pool, filters).await?),
            Database::Mongo(mongo) => mongo.list_app_servers(filters).await,
        }
    }

    pub async fn get_server_by_id(&self, id: u32) -> Result<Option<ServerRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::get_server_by_id(pool, id).await?),
            Database::Mongo(mongo) => mongo.get_server_by_id(id).await,
        }
    }

    pub async fn get_server_by_identifier(
        &self,
        identifier: &str,
    ) -> Result<Option<ServerRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::get_server_by_identifier(pool, identifier).await?),
            Database::Mongo(mongo) => mongo.get_server_by_identifier(identifier).await,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_server(
        &self,
        external_id: Option<String>,
        name: &str,
        description: &str,
        owner_id: u32,
        egg_id: u32,
        image: &str,
        startup: &str,
        memory: u32,
        swap: i32,
        disk: u32,
        io: u32,
        cpu: u32,
        threads: Option<String>,
        oom_disabled: bool,
        skip_scripts: bool,
        allocation_id: u32,
        allocation_additional: &[u32],
        database_limit: u32,
        allocation_limit: u32,
        backup_limit: u32,
        environment: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<ServerRow, DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::create_server(pool, external_id, name, description, owner_id, egg_id, image, startup, memory, swap, disk, io, cpu, threads, oom_disabled, skip_scripts, allocation_id, allocation_additional, database_limit, allocation_limit, backup_limit, environment).await?),
            Database::Mongo(mongo) => mongo.create_server(external_id, name, description, owner_id, egg_id, image, startup, memory, swap, disk, io, cpu, threads, oom_disabled, skip_scripts, allocation_id, allocation_additional, database_limit, allocation_limit, backup_limit, environment).await,
        }
    }

    pub async fn save_server(&self, server: &ServerRow) -> Result<ServerRow, DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::save_server(pool, server).await?),
            Database::Mongo(mongo) => mongo.save_server(server).await,
        }
    }

    pub async fn delete_server(&self, id: u32) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::delete_server(pool, id).await?),
            Database::Mongo(mongo) => mongo.delete_server(id).await,
        }
    }

    pub async fn subuser_permissions(
        &self,
        server_id: u32,
        user_id: u32,
    ) -> Result<Option<String>, DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::subuser_permissions(pool, server_id, user_id).await?),
            Database::Mongo(mongo) => mongo.subuser_permissions(server_id, user_id).await,
        }
    }

    pub async fn is_server_accessible(
        &self,
        server: &ServerRow,
        user_id: u32,
        root_admin: bool,
    ) -> Result<bool, DbError> {
        match self {
            Database::Sql(pool) => {
                Ok(servers::is_server_accessible(pool, server, user_id, root_admin).await?)
            }
            Database::Mongo(mongo) => {
                mongo
                    .is_server_accessible(server, user_id, root_admin)
                    .await
            }
        }
    }

    pub async fn list_allocations(&self, server_id: u32) -> Result<Vec<AllocationRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::list_allocations(pool, server_id).await?),
            Database::Mongo(mongo) => mongo.list_allocations(server_id).await,
        }
    }

    pub async fn update_allocation_notes(&self, allocation_id: u32, server_id: u32, notes: Option<&str>) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::update_allocation_notes(pool, allocation_id, server_id, notes).await?),
            Database::Mongo(mongo) => mongo.update_allocation_notes(allocation_id, server_id, notes).await,
        }
    }

    pub async fn set_primary_allocation(&self, server_id: u32, allocation_id: u32) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::set_primary_allocation(pool, server_id, allocation_id).await?),
            Database::Mongo(mongo) => mongo.set_primary_allocation(server_id, allocation_id).await,
        }
    }

    pub async fn unassign_allocation(&self, server_id: u32, allocation_id: u32) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::unassign_allocation(pool, server_id, allocation_id).await?),
            Database::Mongo(mongo) => mongo.unassign_allocation(server_id, allocation_id).await,
        }
    }

    pub async fn list_egg_variables(
        &self,
        server: &ServerRow,
        only_viewable: bool,
    ) -> Result<Vec<EggVariableRow>, DbError> {
        match self {
            Database::Sql(pool) => {
                Ok(servers::list_egg_variables(pool, server, only_viewable).await?)
            }
            Database::Mongo(mongo) => mongo.list_egg_variables(server, only_viewable).await,
        }
    }

    pub async fn list_egg_tags(&self, egg_id: u32) -> Result<Vec<String>, DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::list_egg_tags(pool, egg_id).await?),
            Database::Mongo(mongo) => mongo.list_egg_tags(egg_id).await,
        }
    }

    // ---- Locations ----

    pub async fn list_locations(
        &self,
        page: u32,
        per_page: u32,
    ) -> Result<(Vec<LocationRow>, u64), DbError> {
        match self {
            Database::Sql(pool) => Ok(locations::list_locations(pool, page, per_page).await?),
            Database::Mongo(mongo) => mongo.list_locations(page, per_page).await,
        }
    }

    pub async fn get_location(&self, id: u32) -> Result<Option<LocationRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(locations::get_location(pool, id).await?),
            Database::Mongo(mongo) => mongo.get_location(id).await,
        }
    }

    pub async fn create_location(
        &self,
        short: &str,
        long: Option<&str>,
    ) -> Result<LocationRow, DbError> {
        match self {
            Database::Sql(pool) => Ok(locations::create_location(pool, short, long).await?),
            Database::Mongo(mongo) => mongo.create_location(short, long).await,
        }
    }

    pub async fn save_location(&self, location: &LocationRow) -> Result<LocationRow, DbError> {
        match self {
            Database::Sql(pool) => Ok(locations::save_location(pool, location).await?),
            Database::Mongo(mongo) => mongo.save_location(location).await,
        }
    }

    pub async fn delete_location(&self, id: u32) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(locations::delete_location(pool, id).await?),
            Database::Mongo(mongo) => mongo.delete_location(id).await,
        }
    }

    // ---- Nodes ----

    pub async fn list_nodes(
        &self,
        page: u32,
        per_page: u32,
    ) -> Result<(Vec<NodeRow>, u64), DbError> {
        match self {
            Database::Sql(pool) => Ok(nodes::list_nodes(pool, page, per_page).await?),
            Database::Mongo(mongo) => mongo.list_nodes(page, per_page).await,
        }
    }

    pub async fn get_node_by_token_id(&self, token_id: &str) -> Result<Option<NodeRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(nodes::get_node_by_token_id(pool, token_id).await?),
            Database::Mongo(mongo) => mongo.get_node_by_token_id(token_id).await,
        }
    }

    pub async fn list_servers_by_node(&self, node_id: u32) -> Result<Vec<ServerRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::list_servers_by_node(pool, node_id).await?),
            Database::Mongo(mongo) => mongo.list_servers_by_node(node_id).await,
        }
    }
    pub async fn reset_server_states(&self, node_id: u32) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::reset_server_states(pool, node_id).await?),
            Database::Mongo(mongo) => mongo.reset_server_states(node_id).await,
        }
    }

    pub async fn get_node(&self, id: u32) -> Result<Option<NodeRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(nodes::get_node(pool, id).await?),
            Database::Mongo(mongo) => mongo.get_node(id).await,
        }
    }

    pub async fn create_node(&self, input: &nodes::NodeCreate) -> Result<NodeRow, DbError> {
        match self {
            Database::Sql(pool) => Ok(nodes::create_node(pool, input).await?),
            Database::Mongo(mongo) => mongo.create_node(input).await,
        }
    }

    pub async fn save_node(&self, node: &NodeRow) -> Result<NodeRow, DbError> {
        match self {
            Database::Sql(pool) => Ok(nodes::save_node(pool, node).await?),
            Database::Mongo(mongo) => mongo.save_node(node).await,
        }
    }

    pub async fn delete_node(&self, id: u32) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(nodes::delete_node(pool, id).await?),
            Database::Mongo(mongo) => mongo.delete_node(id).await,
        }
    }

    pub async fn count_servers_by_node(&self, node_id: u32) -> Result<u64, DbError> {
        match self {
            Database::Sql(pool) => Ok(nodes::count_servers_by_node(pool, node_id).await?),
            Database::Mongo(mongo) => mongo.count_servers_by_node(node_id).await,
        }
    }

    // ---- Application eggs, tags, external IDs, node allocations ----

    pub async fn list_eggs(
        &self,
        filters: &application::EggFilters,
        page: u32,
        per_page: u32,
    ) -> Result<(Vec<EggRow>, u64), DbError> {
        match self {
            Database::Sql(pool) => Ok(application::list_eggs(pool, filters, page, per_page).await?),
            Database::Mongo(mongo) => mongo.list_eggs(filters, page, per_page).await,
        }
    }

    pub async fn get_egg(&self, id: u32) -> Result<Option<EggRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(application::get_egg(pool, id).await?),
            Database::Mongo(mongo) => mongo.get_egg(id).await,
        }
    }

    pub async fn egg_variables(&self, egg_id: u32) -> Result<Vec<AppEggVariableRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(application::egg_variables(pool, egg_id).await?),
            Database::Mongo(mongo) => mongo.egg_variables(egg_id).await,
        }
    }

    pub async fn egg_tag_rows(&self, egg_id: u32) -> Result<Vec<TagRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(application::egg_tag_rows(pool, egg_id).await?),
            Database::Mongo(mongo) => mongo.egg_tag_rows(egg_id).await,
        }
    }

    pub async fn list_tags(
        &self,
        filters: &application::TagFilters,
        page: u32,
        per_page: u32,
    ) -> Result<(Vec<TagRow>, u64), DbError> {
        match self {
            Database::Sql(pool) => Ok(application::list_tags(pool, filters, page, per_page).await?),
            Database::Mongo(mongo) => mongo.list_tags(filters, page, per_page).await,
        }
    }

    pub async fn get_tag(&self, id: u32) -> Result<Option<TagRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(application::get_tag(pool, id).await?),
            Database::Mongo(mongo) => mongo.get_tag(id).await,
        }
    }

    pub async fn tag_eggs(&self, tag_id: u32) -> Result<Vec<EggRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(application::tag_eggs(pool, tag_id).await?),
            Database::Mongo(mongo) => mongo.tag_eggs(tag_id).await,
        }
    }

    pub async fn tag_nodes(&self, tag_id: u32) -> Result<Vec<NodeRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(application::tag_nodes(pool, tag_id).await?),
            Database::Mongo(mongo) => mongo.tag_nodes(tag_id).await,
        }
    }

    pub async fn get_user_by_external_id(
        &self,
        external_id: &str,
    ) -> Result<Option<UserRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(application::get_user_by_external_id(pool, external_id).await?),
            Database::Mongo(mongo) => mongo.get_user_by_external_id(external_id).await,
        }
    }

    pub async fn list_server_databases(&self, server_id: u32) -> Result<Vec<crate::models::ServerDatabaseRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::list_server_databases(pool, server_id).await?),
            Database::Mongo(mongo) => mongo.list_server_databases(server_id).await,
        }
    }

    pub async fn get_server_database(&self, id: u32) -> Result<Option<crate::models::ServerDatabaseRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::get_server_database(pool, id).await?),
            Database::Mongo(mongo) => mongo.get_server_database(id).await,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_server_database(
        &self,
        server_id: u32,
        host_id: u32,
        database: &str,
        username: &str,
        password_encrypted: &str,
        remote: &str,
        max_connections: i32,
    ) -> Result<crate::models::ServerDatabaseRow, DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::create_server_database(pool, server_id, host_id, database, username, password_encrypted, remote, max_connections).await?),
            Database::Mongo(mongo) => mongo.create_server_database(server_id, host_id, database, username, password_encrypted, remote, max_connections).await,
        }
    }

    pub async fn delete_server_database(&self, id: u32) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::delete_server_database(pool, id).await?),
            Database::Mongo(mongo) => mongo.delete_server_database(id).await,
        }
    }

    pub async fn reset_server_database_password(&self, id: u32, password_encrypted: &str) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::reset_server_database_password(pool, id, password_encrypted).await?),
            Database::Mongo(mongo) => mongo.reset_server_database_password(id, password_encrypted).await,
        }
    }

    pub async fn get_server_by_external_id(
        &self,
        external_id: &str,
    ) -> Result<Option<ServerRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(application::get_server_by_external_id(pool, external_id).await?),
            Database::Mongo(mongo) => mongo.get_server_by_external_id(external_id).await,
        }
    }

    pub async fn node_allocations(
        &self,
        node_id: u32,
        page: u32,
        per_page: u32,
    ) -> Result<(Vec<AppAllocationRow>, u64), DbError> {
        match self {
            Database::Sql(pool) => Ok(application::node_allocations(pool, node_id, page, per_page).await?),
            Database::Mongo(mongo) => mongo.node_allocations(node_id, page, per_page).await,
        }
    }

    pub async fn create_allocation(&self, node_id: u32, ip: &str, ip_alias: Option<&str>, port: u16) -> Result<AppAllocationRow, DbError> {
        match self {
            Database::Sql(pool) => Ok(nodes::create_allocation(pool, node_id, ip, ip_alias, port).await?),
            Database::Mongo(mongo) => mongo.create_allocation(node_id, ip, ip_alias, port).await,
        }
    }

    pub async fn delete_allocation(&self, id: u32) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(nodes::delete_allocation(pool, id).await?),
            Database::Mongo(mongo) => mongo.delete_allocation(id).await,
        }
    }

    pub async fn get_allocation(&self, id: u32) -> Result<Option<AppAllocationRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(nodes::get_allocation(pool, id).await?),
            Database::Mongo(mongo) => mongo.get_allocation(id).await,
        }
    }

    pub async fn update_server_variable(&self, server_id: u32, variable_id: u32, value: &str) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(servers::update_server_variable(pool, server_id, variable_id, value).await?),
            Database::Mongo(mongo) => mongo.update_server_variable(server_id, variable_id, value).await,
        }
    }

    // ---- Client subusers, schedules ----

    pub async fn list_subusers(&self, server_id: u32) -> Result<Vec<SubuserRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::list_subusers(pool, server_id).await?),
            Database::Mongo(mongo) => mongo.list_subusers(server_id).await,
        }
    }

    pub async fn create_subuser(&self, server_id: u32, user_id: u32, permissions: &[String]) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(client::create_subuser(pool, server_id, user_id, permissions).await?),
            Database::Mongo(mongo) => mongo.create_subuser(server_id, user_id, permissions).await,
        }
    }

    pub async fn update_subuser(&self, server_id: u32, user_id: u32, permissions: &[String]) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(client::update_subuser(pool, server_id, user_id, permissions).await?),
            Database::Mongo(mongo) => mongo.update_subuser(server_id, user_id, permissions).await,
        }
    }

    pub async fn delete_subuser(&self, server_id: u32, user_id: u32) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(client::delete_subuser(pool, server_id, user_id).await?),
            Database::Mongo(mongo) => mongo.delete_subuser(server_id, user_id).await,
        }
    }

    pub async fn list_backups(&self, server_id: u32) -> Result<Vec<BackupRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::list_backups(pool, server_id).await?),
            Database::Mongo(mongo) => mongo.list_backups(server_id).await,
        }
    }

    pub async fn get_backup(&self, server_id: u32, backup_id: i64) -> Result<Option<BackupRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::get_backup(pool, server_id, backup_id).await?),
            Database::Mongo(mongo) => mongo.get_backup(server_id, backup_id).await,
        }
    }

    pub async fn create_backup(&self, server_id: u32, uuid: &str, name: &str, ignored_files: &str, disk: &str, is_locked: bool) -> Result<BackupRow, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::create_backup(pool, server_id, uuid, name, ignored_files, disk, is_locked).await?),
            Database::Mongo(mongo) => mongo.create_backup(server_id, uuid, name, ignored_files, disk, is_locked).await,
        }
    }

    pub async fn toggle_backup_lock(&self, backup_id: i64) -> Result<BackupRow, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::toggle_backup_lock(pool, backup_id).await?),
            Database::Mongo(mongo) => mongo.toggle_backup_lock(backup_id).await,
        }
    }

    pub async fn delete_backup(&self, backup_id: i64) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(client::delete_backup(pool, backup_id).await?),
            Database::Mongo(mongo) => mongo.delete_backup(backup_id).await,
        }
    }

    pub async fn update_user_totp(&self, user_id: u32, totp_secret: Option<&str>, use_totp: bool) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(client::update_user_totp(pool, user_id, totp_secret, use_totp).await?),
            Database::Mongo(mongo) => mongo.update_user_totp(user_id, totp_secret, use_totp).await,
        }
    }

    pub async fn list_ssh_keys(&self, user_id: u32) -> Result<Vec<SshKeyRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::list_ssh_keys(pool, user_id).await?),
            Database::Mongo(mongo) => mongo.list_ssh_keys(user_id).await,
        }
    }

    pub async fn create_ssh_key(&self, user_id: u32, name: &str, public_key: &str, fingerprint: &str) -> Result<SshKeyRow, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::create_ssh_key(pool, user_id, name, public_key, fingerprint).await?),
            Database::Mongo(mongo) => mongo.create_ssh_key(user_id, name, public_key, fingerprint).await,
        }
    }

    pub async fn delete_ssh_key(&self, user_id: u32, key_id: u32) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(client::delete_ssh_key(pool, user_id, key_id).await?),
            Database::Mongo(mongo) => mongo.delete_ssh_key(user_id, key_id).await,
        }
    }

    pub async fn list_activity(&self, user_id: u32, page: u32, per_page: u32) -> Result<Vec<ActivityLogRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::list_activity(pool, user_id, page, per_page).await?),
            Database::Mongo(mongo) => mongo.list_activity(user_id, page, per_page).await,
        }
    }

    pub async fn replace_recovery_tokens(&self, user_id: u32, tokens: &[String]) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(client::replace_recovery_tokens(pool, user_id, tokens).await?),
            Database::Mongo(mongo) => mongo.replace_recovery_tokens(user_id, tokens).await,
        }
    }
    pub async fn delete_recovery_tokens(&self, user_id: u32) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(client::delete_recovery_tokens(pool, user_id).await?),
            Database::Mongo(mongo) => mongo.delete_recovery_tokens(user_id).await,
        }
    }

    pub async fn list_schedules(&self, server_id: u32) -> Result<Vec<ScheduleRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::list_schedules(pool, server_id).await?),
            Database::Mongo(mongo) => mongo.list_schedules(server_id).await,
        }
    }

    pub async fn get_schedule(
        &self,
        server_id: u32,
        schedule_id: u32,
    ) -> Result<Option<ScheduleRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::get_schedule(pool, server_id, schedule_id).await?),
            Database::Mongo(mongo) => mongo.get_schedule(server_id, schedule_id).await,
        }
    }

    pub async fn list_tasks(&self, schedule_id: u32) -> Result<Vec<TaskRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::list_tasks(pool, schedule_id).await?),
            Database::Mongo(mongo) => mongo.list_tasks(schedule_id).await,
        }
    }

    pub async fn create_schedule(
        &self,
        server_id: u32,
        name: &str,
        minute: &str,
        hour: &str,
        day_of_month: &str,
        month: &str,
        day_of_week: &str,
        is_active: bool,
        only_when_online: bool,
    ) -> Result<ScheduleRow, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::create_schedule(pool, server_id, name, minute, hour, day_of_month, month, day_of_week, is_active, only_when_online).await?),
            Database::Mongo(mongo) => mongo.create_schedule(server_id, name, minute, hour, day_of_month, month, day_of_week, is_active, only_when_online).await,
        }
    }

    pub async fn update_schedule(
        &self,
        schedule_id: u32,
        server_id: u32,
        name: &str,
        minute: &str,
        hour: &str,
        day_of_month: &str,
        month: &str,
        day_of_week: &str,
        is_active: bool,
        only_when_online: bool,
    ) -> Result<ScheduleRow, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::update_schedule(pool, schedule_id, server_id, name, minute, hour, day_of_month, month, day_of_week, is_active, only_when_online).await?),
            Database::Mongo(mongo) => mongo.update_schedule(schedule_id, server_id, name, minute, hour, day_of_month, month, day_of_week, is_active, only_when_online).await,
        }
    }

    pub async fn delete_schedule(&self, schedule_id: u32, server_id: u32) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(client::delete_schedule(pool, schedule_id, server_id).await?),
            Database::Mongo(mongo) => mongo.delete_schedule(schedule_id, server_id).await,
        }
    }

    pub async fn create_task(
        &self,
        schedule_id: u32,
        sequence_id: u32,
        action: &str,
        payload: &str,
        time_offset: u32,
        continue_on_failure: bool,
    ) -> Result<TaskRow, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::create_task(pool, schedule_id, sequence_id, action, payload, time_offset, continue_on_failure).await?),
            Database::Mongo(mongo) => mongo.create_task(schedule_id, sequence_id, action, payload, time_offset, continue_on_failure).await,
        }
    }

    pub async fn update_task(
        &self,
        task_id: u32,
        schedule_id: u32,
        sequence_id: u32,
        action: &str,
        payload: &str,
        time_offset: u32,
        continue_on_failure: bool,
    ) -> Result<TaskRow, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::update_task(pool, task_id, schedule_id, sequence_id, action, payload, time_offset, continue_on_failure).await?),
            Database::Mongo(mongo) => mongo.update_task(task_id, schedule_id, sequence_id, action, payload, time_offset, continue_on_failure).await,
        }
    }

    pub async fn delete_task(&self, task_id: u32, schedule_id: u32) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(client::delete_task(pool, task_id, schedule_id).await?),
            Database::Mongo(mongo) => mongo.delete_task(task_id, schedule_id).await,
        }
    }

    // ---- Remote daemon helpers ----

    pub async fn get_backup_by_uuid(&self, uuid: &str) -> Result<Option<BackupRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::get_backup_by_uuid(pool, uuid).await?),
            Database::Mongo(mongo) => mongo.get_backup_by_uuid(uuid).await,
        }
    }

    pub async fn update_backup_status(
        &self,
        backup_id: i64,
        is_successful: bool,
        checksum: Option<String>,
        bytes: i64,
        completed_at: chrono::DateTime<chrono::Utc>,
        is_locked: bool,
    ) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(client::update_backup_status(pool, backup_id, is_successful, checksum, bytes, completed_at, is_locked).await?),
            Database::Mongo(mongo) => mongo.update_backup_status(backup_id, is_successful, checksum, bytes, completed_at, is_locked).await,
        }
    }

    pub async fn get_active_transfer(&self, server_id: u32) -> Result<Option<ServerTransferRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::get_active_transfer(pool, server_id).await?),
            Database::Mongo(mongo) => mongo.get_active_transfer(server_id).await,
        }
    }

    pub async fn save_transfer(&self, transfer: &ServerTransferRow) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(client::save_transfer(pool, transfer).await?),
            Database::Mongo(mongo) => mongo.save_transfer(transfer).await,
        }
    }

    pub async fn unassign_allocations(&self, ids: &[u32]) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(client::unassign_allocations(pool, ids).await?),
            Database::Mongo(mongo) => mongo.unassign_allocations(ids).await,
        }
    }

    pub async fn create_activity_log(
        &self,
        event: &str,
        ip: &str,
        properties: &str,
        timestamp: chrono::DateTime<chrono::Utc>,
        actor_id: Option<u32>,
        actor_type: Option<&str>,
    ) -> Result<i64, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::create_activity_log(pool, event, ip, properties, timestamp, actor_id, actor_type).await?),
            Database::Mongo(mongo) => mongo.create_activity_log(event, ip, properties, timestamp, actor_id, actor_type).await,
        }
    }

    pub async fn create_activity_subject(
        &self,
        activity_log_id: i64,
        subject_type: &str,
        subject_id: i64,
    ) -> Result<(), DbError> {
        match self {
            Database::Sql(pool) => Ok(client::create_activity_subject(pool, activity_log_id, subject_type, subject_id).await?),
            Database::Mongo(mongo) => mongo.create_activity_subject(activity_log_id, subject_type, subject_id).await,
        }
    }

    pub async fn list_restoring_servers_by_node(&self, node_id: u32) -> Result<Vec<ServerRow>, DbError> {
        Ok(self
            .list_servers_by_node(node_id)
            .await?
            .into_iter()
            .filter(|s| s.status.as_deref() == Some("restoring_backup"))
            .collect())
    }

    pub async fn list_backups_for_servers(&self, server_ids: &[u32]) -> Result<Vec<BackupRow>, DbError> {
        match self {
            Database::Sql(pool) => Ok(client::list_backups_for_servers(pool, server_ids).await?),
            Database::Mongo(mongo) => mongo.list_backups_for_servers(server_ids).await,
        }
    }
}

/// SQL lookup for API keys, kept here so `db::users` stays focused on users.
mod auth_sql {
    use crate::models::ApiKeyRow;
    use sqlx::mysql::MySqlPool;

    pub async fn get_api_key_by_identifier(
        pool: &MySqlPool,
        identifier: &str,
    ) -> Result<Option<ApiKeyRow>, sqlx::Error> {
        let row = sqlx::query(
            "SELECT id, user_id, key_type, identifier, token, allowed_ips, memo, last_used_at, created_at, \
             expires_at, r_servers, r_nodes, r_allocations, r_users, r_locations, r_nests, r_eggs, \
             r_database_hosts, r_server_databases FROM api_keys WHERE identifier = ? LIMIT 1",
        )
        .bind(identifier)
        .fetch_optional(pool)
        .await?;
        row.as_ref().map(ApiKeyRow::from_row).transpose()
    }
}
