use super::servers::{AppServerFilters, ClientServerFilters};
use super::users::{NewUser, UserFilters};
use super::DbError;
use crate::models::{
    ActivityLogRow, AllocationRow, ApiKeyRow, AppAllocationRow, AppEggVariableRow, BackupRow, EggRow, EggVariableRow,
    LocationRow, NodeRow, ScheduleRow, ServerRow, ServerTransferRow, SshKeyRow, SubuserRow, TagRow, TaskRow, UserRow,
};
use futures_util::StreamExt;
use mongodb::bson::{doc, Bson, Document};
use chrono::{DateTime, NaiveDateTime, Utc};
use mongodb::options::{FindOneAndUpdateOptions, IndexOptions, ReturnDocument};
use mongodb::{Client, Collection, Database, IndexModel};
use uuid::Uuid;

#[derive(Clone)]
pub struct MongoDb {
    db: Database,
}

// ---------- BSON helpers ----------

fn b_i64(value: Option<&Bson>) -> i64 {
    match value {
        Some(Bson::Int64(number)) => *number,
        Some(Bson::Int32(number)) => i64::from(*number),
        Some(Bson::Double(number)) => *number as i64,
        Some(Bson::Boolean(flag)) => i64::from(*flag),
        _ => 0,
    }
}

fn b_u32(value: Option<&Bson>) -> u32 {
    b_i64(value).max(0) as u32
}

fn b_bool(value: Option<&Bson>) -> bool {
    match value {
        Some(Bson::Boolean(flag)) => *flag,
        Some(Bson::Int32(number)) => *number != 0,
        Some(Bson::Int64(number)) => *number != 0,
        Some(Bson::Double(number)) => *number != 0.0,
        _ => false,
    }
}

fn b_string(value: Option<&Bson>) -> String {
    match value {
        Some(Bson::String(text)) => text.clone(),
        Some(Bson::ObjectId(id)) => id.to_hex(),
        _ => String::new(),
    }
}

fn b_opt_string(value: Option<&Bson>) -> Option<String> {
    match value {
        Some(Bson::String(text)) => Some(text.clone()),
        _ => None,
    }
}

fn opt_u32(value: Option<&Bson>) -> Option<u32> {
    match value {
        Some(Bson::Int32(number)) => Some(*number as u32),
        Some(Bson::Int64(number)) => Some(*number as u32),
        Some(Bson::Double(number)) => Some(*number as u32),
        _ => None,
    }
}

fn parse_date_string(text: &str) -> Option<DateTime<Utc>> {
    if let Ok(date) = DateTime::parse_from_rfc3339(text) {
        return Some(date.with_timezone(&Utc));
    }
    for format in [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
    ] {
        if let Ok(date) = NaiveDateTime::parse_from_str(text, format) {
            return Some(date.and_utc());
        }
    }
    None
}

fn b_date(value: Option<&Bson>) -> Option<DateTime<Utc>> {
    match value {
        Some(Bson::DateTime(date)) => Some(date.to_chrono()),
        Some(Bson::String(text)) => parse_date_string(text),
        _ => None,
    }
}

fn opt_date(value: Option<DateTime<Utc>>) -> Bson {
    match value {
        Some(date) => Bson::DateTime(mongodb::bson::DateTime::from_chrono(date)),
        None => Bson::Null,
    }
}

fn opt_string(value: &Option<String>) -> Bson {
    match value {
        Some(text) => Bson::String(text.clone()),
        None => Bson::Null,
    }
}

fn eq_ci(left: &str, right: &str) -> bool {
    left.to_lowercase() == right.to_lowercase()
}

fn contains_ci(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

// ---------- Document <-> row mapping ----------

fn user_from_doc(doc: &Document) -> UserRow {
    UserRow {
        id: b_u32(doc.get("id").or_else(|| doc.get("_id"))),
        external_id: b_opt_string(doc.get("external_id")),
        uuid: b_string(doc.get("uuid")),
        username: b_string(doc.get("username")),
        email: b_string(doc.get("email")),
        name_first: b_opt_string(doc.get("name_first")),
        name_last: b_opt_string(doc.get("name_last")),
        password: b_string(doc.get("password")),
        language: {
            let value = b_string(doc.get("language"));
            if value.is_empty() {
                "en".to_string()
            } else {
                value
            }
        },
        root_admin: b_bool(doc.get("root_admin")),
        use_totp: b_bool(doc.get("use_totp")),
        totp_secret: b_opt_string(doc.get("totp_secret")),
        avatar: b_opt_string(doc.get("avatar")),
        created_at: b_date(doc.get("created_at")),
        updated_at: b_date(doc.get("updated_at")),
    }
}

fn user_to_doc(user: &UserRow) -> Document {
    let mut doc = doc! {
        "_id": i64::from(user.id),
        "id": i64::from(user.id),
        "external_id": opt_string(&user.external_id),
        "uuid": &user.uuid,
        "username": &user.username,
        "email": &user.email,
        "name_first": opt_string(&user.name_first),
        "name_last": opt_string(&user.name_last),
        "password": &user.password,
        "language": &user.language,
        "root_admin": user.root_admin,
        "use_totp": user.use_totp,
        "totp_secret": opt_string(&user.totp_secret),
        "avatar": opt_string(&user.avatar),
        "created_at": opt_date(user.created_at),
        "updated_at": opt_date(user.updated_at),
    };
    doc.remove("_id");
    let mut full = doc! { "_id": i64::from(user.id) };
    full.extend(doc);
    full
}

fn api_key_from_doc(doc: &Document) -> ApiKeyRow {
    ApiKeyRow {
        id: b_u32(doc.get("id").or_else(|| doc.get("_id"))),
        user_id: b_u32(doc.get("user_id")),
        key_type: b_u32(doc.get("key_type")) as u8,
        identifier: b_opt_string(doc.get("identifier")),
        token: b_string(doc.get("token")),
        allowed_ips: b_opt_string(doc.get("allowed_ips")),
        memo: b_opt_string(doc.get("memo")),
        last_used_at: b_date(doc.get("last_used_at")),
        created_at: b_date(doc.get("created_at")),
        expires_at: b_date(doc.get("expires_at")),
        r_servers: b_u32(doc.get("r_servers")) as u8,
        r_nodes: b_u32(doc.get("r_nodes")) as u8,
        r_allocations: b_u32(doc.get("r_allocations")) as u8,
        r_users: b_u32(doc.get("r_users")) as u8,
        r_locations: b_u32(doc.get("r_locations")) as u8,
        r_nests: b_u32(doc.get("r_nests")) as u8,
        r_eggs: b_u32(doc.get("r_eggs")) as u8,
        r_database_hosts: b_u32(doc.get("r_database_hosts")) as u8,
        r_server_databases: b_u32(doc.get("r_server_databases")) as u8,
    }
}

fn egg_from_doc(doc: &Document) -> EggRow {
    EggRow {
        id: b_u32(doc.get("id").or_else(|| doc.get("_id"))),
        uuid: b_string(doc.get("uuid")),
        nest_id: opt_u32(doc.get("nest_id")),
        author: b_string(doc.get("author")),
        name: b_string(doc.get("name")),
        description: b_opt_string(doc.get("description")),
        docker_images: b_opt_string(doc.get("docker_images")),
        file_denylist: b_opt_string(doc.get("file_denylist")),
        config_files: b_opt_string(doc.get("config_files")),
        config_startup: b_opt_string(doc.get("config_startup")),
        config_logs: b_opt_string(doc.get("config_logs")),
        config_stop: b_opt_string(doc.get("config_stop")),
        config_from: opt_u32(doc.get("config_from")),
        startup: b_string(doc.get("startup")),
        script_container: b_string(doc.get("script_container")),
        copy_script_from: opt_u32(doc.get("copy_script_from")),
        script_entry: b_string(doc.get("script_entry")),
        script_is_privileged: b_bool(doc.get("script_is_privileged")),
        script_install: b_opt_string(doc.get("script_install")),
        created_at: b_date(doc.get("created_at")),
        updated_at: b_date(doc.get("updated_at")),
    }
}

fn tag_from_doc(doc: &Document) -> TagRow {
    TagRow {
        id: b_u32(doc.get("id").or_else(|| doc.get("_id"))),
        name: b_string(doc.get("name")),
        slug: b_string(doc.get("slug")),
        color: b_opt_string(doc.get("color")),
        legacy_nest_id: opt_u32(doc.get("legacy_nest_id")),
        created_at: b_date(doc.get("created_at")),
        updated_at: b_date(doc.get("updated_at")),
    }
}

fn schedule_from_doc(doc: &Document) -> ScheduleRow {
    ScheduleRow {
        id: b_u32(doc.get("id").or_else(|| doc.get("_id"))),
        server_id: b_u32(doc.get("server_id")),
        name: b_string(doc.get("name")),
        cron_day_of_week: b_string(doc.get("cron_day_of_week")),
        cron_month: b_string(doc.get("cron_month")),
        cron_day_of_month: b_string(doc.get("cron_day_of_month")),
        cron_hour: b_string(doc.get("cron_hour")),
        cron_minute: b_string(doc.get("cron_minute")),
        is_active: b_bool(doc.get("is_active")),
        is_processing: b_bool(doc.get("is_processing")),
        only_when_online: b_bool(doc.get("only_when_online")),
        last_run_at: b_date(doc.get("last_run_at")),
        next_run_at: b_date(doc.get("next_run_at")),
        created_at: b_date(doc.get("created_at")),
        updated_at: b_date(doc.get("updated_at")),
    }
}

fn task_from_doc(doc: &Document) -> TaskRow {
    TaskRow {
        id: b_u32(doc.get("id").or_else(|| doc.get("_id"))),
        schedule_id: b_u32(doc.get("schedule_id")),
        sequence_id: b_u32(doc.get("sequence_id")),
        action: b_string(doc.get("action")),
        payload: b_string(doc.get("payload")),
        time_offset: b_u32(doc.get("time_offset")),
        is_queued: b_bool(doc.get("is_queued")),
        continue_on_failure: b_bool(doc.get("continue_on_failure")),
        created_at: b_date(doc.get("created_at")),
        updated_at: b_date(doc.get("updated_at")),
    }
}

fn node_from_doc(doc: &Document, sum_memory: u64, sum_disk: u64) -> NodeRow {
    NodeRow {
        id: b_u32(doc.get("id").or_else(|| doc.get("_id"))),
        uuid: b_string(doc.get("uuid")),
        public: b_bool(doc.get("public")),
        name: b_string(doc.get("name")),
        description: b_opt_string(doc.get("description")),
        location_id: b_u32(doc.get("location_id")),
        fqdn: b_string(doc.get("fqdn")),
        scheme: b_string(doc.get("scheme")),
        behind_proxy: b_bool(doc.get("behind_proxy")),
        maintenance_mode: b_bool(doc.get("maintenance_mode")),
        memory: b_u32(doc.get("memory")),
        memory_overallocate: b_i64(doc.get("memory_overallocate")) as i32,
        disk: b_u32(doc.get("disk")),
        disk_overallocate: b_i64(doc.get("disk_overallocate")) as i32,
        upload_size: b_u32(doc.get("upload_size")),
        daemon_listen: b_u32(doc.get("daemonListen")) as u16,
        daemon_sftp: b_u32(doc.get("daemonSFTP")) as u16,
        daemon_base: b_string(doc.get("daemonBase")),
        daemon_token_id: b_string(doc.get("daemon_token_id")),
        daemon_token: b_string(doc.get("daemon_token")),
        created_at: b_date(doc.get("created_at")),
        updated_at: b_date(doc.get("updated_at")),
        sum_memory,
        sum_disk,
    }
}

fn location_from_doc(doc: &Document) -> LocationRow {
    LocationRow {
        id: b_u32(doc.get("id").or_else(|| doc.get("_id"))),
        short: b_string(doc.get("short")),
        long: b_opt_string(doc.get("long")),
        created_at: b_date(doc.get("created_at")),
        updated_at: b_date(doc.get("updated_at")),
    }
}

fn server_from_docs(
    server: &Document,
    node: Option<&Document>,
    egg: Option<&Document>,
) -> ServerRow {
    let node = node.cloned().unwrap_or_default();
    ServerRow {
        id: b_u32(server.get("id").or_else(|| server.get("_id"))),
        external_id: b_opt_string(server.get("external_id")),
        uuid: b_string(server.get("uuid")),
        uuid_short: b_string(server.get("uuidShort").or_else(|| server.get("uuid_short"))),
        node_id: b_u32(server.get("node_id")),
        name: b_string(server.get("name")),
        description: b_string(server.get("description")),
        status: b_opt_string(server.get("status")),
        skip_scripts: b_bool(server.get("skip_scripts")),
        owner_id: b_u32(server.get("owner_id")),
        memory: b_u32(server.get("memory")),
        swap: b_i64(server.get("swap")) as i32,
        disk: b_u32(server.get("disk")),
        io: b_u32(server.get("io")),
        cpu: b_u32(server.get("cpu")),
        threads: b_opt_string(server.get("threads")),
        oom_disabled: b_bool(server.get("oom_disabled")),
        allocation_id: b_u32(server.get("allocation_id")),
        egg_id: b_u32(server.get("egg_id")),
        startup: b_string(server.get("startup")),
        image: b_string(server.get("image")),
        allocation_limit: server
            .get("allocation_limit")
            .filter(|value| !matches!(value, Bson::Null))
            .map(|value| b_u32(Some(value))),
        database_limit: server
            .get("database_limit")
            .filter(|value| !matches!(value, Bson::Null))
            .map(|value| b_u32(Some(value))),
        backup_limit: b_u32(server.get("backup_limit")),
        created_at: b_date(server.get("created_at")),
        updated_at: b_date(server.get("updated_at")),
        installed_at: b_date(server.get("installed_at")),
        node_name: b_string(node.get("name")),
        node_fqdn: b_string(node.get("fqdn")),
        node_scheme: b_string(node.get("scheme")),
        node_listen: b_u32(node.get("daemonListen")) as u16,
        node_sftp: b_u32(node.get("daemonSFTP")) as u16,
        node_upload_size: b_u32(node.get("upload_size")),
        node_maintenance: b_bool(node.get("maintenance_mode")),
        node_daemon_token_id: b_string(node.get("daemon_token_id")),
        node_daemon_token: b_string(node.get("daemon_token")),
        node_location_id: b_u32(node.get("location_id")),
        egg_features: egg.and_then(|doc| b_opt_string(doc.get("features"))),
    }
}

impl MongoDb {
    /// Connect with a `mongodb://host:port/database` URL; the database name comes from the URL.
    pub async fn connect(uri: &str) -> Result<Self, String> {
        let client = Client::with_uri_str(uri)
            .await
            .map_err(|error| format!("failed to connect to MongoDB: {error}"))?;
        let db = client.default_database().ok_or_else(|| {
            "MongoDB DATABASE_URL must include the database name, e.g. mongodb://127.0.0.1:27017/panel"
                .to_string()
        })?;
        Ok(Self { db })
    }

    pub fn database(&self) -> &Database {
        &self.db
    }

    fn coll(&self, name: &str) -> Collection<Document> {
        self.db.collection(name)
    }

    async fn find_all(&self, collection: &str, filter: Document) -> Result<Vec<Document>, DbError> {
        let mut cursor = self.coll(collection).find(filter, None).await?;
        let mut docs = Vec::new();
        while let Some(doc) = cursor.next().await {
            docs.push(doc?);
        }
        Ok(docs)
    }

    async fn next_id(&self, name: &str) -> Result<u32, DbError> {
        let options = FindOneAndUpdateOptions::builder()
            .upsert(true)
            .return_document(ReturnDocument::After)
            .build();
        let updated = self
            .coll("counters")
            .find_one_and_update(
                doc! { "_id": name },
                doc! { "$inc": { "seq": 1i64 } },
                options,
            )
            .await?;
        Ok(updated.map(|doc| b_u32(doc.get("seq"))).unwrap_or(1))
    }

    async fn hydrate_server(&self, server: Option<Document>) -> Result<Option<ServerRow>, DbError> {
        let Some(server) = server else {
            return Ok(None);
        };
        let node_id = b_i64(server.get("node_id"));
        let node = self.coll("nodes").find_one(doc! { "_id": node_id }, None).await?;
        let egg_id = b_i64(server.get("egg_id"));
        let egg = self.coll("eggs").find_one(doc! { "_id": egg_id }, None).await?;
        Ok(Some(server_from_docs(&server, node.as_ref(), egg.as_ref())))
    }

    // ---------- Auth storage (opaque tokens + API keys) ----------

    /// Create the unique token-hash index used for opaque `floud_` tokens.
    pub async fn ensure_auth_storage(&self) -> Result<(), DbError> {
        let index = IndexModel::builder()
            .keys(doc! { "token_hash": 1 })
            .options(IndexOptions::builder().unique(true).build())
            .build();
        self.coll("floud_tokens").create_index(index, None).await?;
        Ok(())
    }

    pub async fn create_user_token(
        &self,
        user_id: u32,
        token_hash: &str,
        expires_at: DateTime<Utc>,
    ) -> Result<(), DbError> {
        self.coll("floud_tokens")
            .insert_one(
                doc! {
                    "user_id": i64::from(user_id),
                    "token_hash": token_hash,
                    "expires_at": Bson::DateTime(mongodb::bson::DateTime::from_chrono(expires_at)),
                    "created_at": Bson::DateTime(mongodb::bson::DateTime::from_chrono(Utc::now())),
                },
                None,
            )
            .await?;
        Ok(())
    }

    pub async fn find_user_id_by_token_hash(&self, token_hash: &str) -> Result<Option<u32>, DbError> {
        let found = self
            .coll("floud_tokens")
            .find_one(doc! { "token_hash": token_hash }, None)
            .await?;
        let Some(doc) = found else {
            return Ok(None);
        };
        if let Some(expires_at) = b_date(doc.get("expires_at")) {
            if expires_at < Utc::now() {
                return Ok(None);
            }
        }
        Ok(Some(b_u32(doc.get("user_id"))))
    }

    pub async fn delete_user_token(&self, token_hash: &str) -> Result<bool, DbError> {
        let result = self
            .coll("floud_tokens")
            .delete_one(doc! { "token_hash": token_hash }, None)
            .await?;
        Ok(result.deleted_count > 0)
    }

    // ---------- API keys ----------

    pub async fn list_account_api_keys(&self, user_id: u32) -> Result<Vec<ApiKeyRow>, DbError> {
        let mut docs = self
            .find_all(
                "api_keys",
                doc! { "user_id": i64::from(user_id), "key_type": 1i64 },
            )
            .await?;
        docs.sort_by_key(|doc| b_u32(doc.get("id").or_else(|| doc.get("_id"))));
        Ok(docs.iter().map(api_key_from_doc).collect())
    }

    pub async fn count_account_api_keys(&self, user_id: u32) -> Result<u64, DbError> {
        let total = self
            .coll("api_keys")
            .count_documents(
                doc! { "user_id": i64::from(user_id), "key_type": 1i64 },
                None,
            )
            .await?;
        Ok(total)
    }

    pub async fn insert_account_api_key(
        &self,
        user_id: u32,
        identifier: &str,
        encrypted_token: &str,
        memo: &str,
        allowed_ips: Option<&str>,
    ) -> Result<ApiKeyRow, DbError> {
        let id = self.next_id("api_keys").await?;
        let now = Bson::DateTime(mongodb::bson::DateTime::from_chrono(Utc::now()));
        let allowed_ips_value = match allowed_ips {
            Some(value) => Bson::String(value.to_string()),
            None => Bson::Null,
        };
        let document = doc! {
            "_id": i64::from(id),
            "id": i64::from(id),
            "user_id": i64::from(user_id),
            "key_type": 1i64,
            "identifier": identifier,
            "token": encrypted_token,
            "allowed_ips": allowed_ips_value,
            "memo": memo,
            "last_used_at": Bson::Null,
            "expires_at": Bson::Null,
            "created_at": now.clone(),
            "updated_at": now,
            "r_servers": 0i64,
            "r_nodes": 0i64,
            "r_allocations": 0i64,
            "r_users": 0i64,
            "r_locations": 0i64,
            "r_nests": 0i64,
            "r_eggs": 0i64,
            "r_database_hosts": 0i64,
            "r_server_databases": 0i64,
        };
        self.coll("api_keys").insert_one(document.clone(), None).await?;
        Ok(api_key_from_doc(&document))
    }

    pub async fn delete_account_api_key(&self, user_id: u32, identifier: &str) -> Result<bool, DbError> {
        let result = self
            .coll("api_keys")
            .delete_one(
                doc! {
                    "user_id": i64::from(user_id),
                    "key_type": 1i64,
                    "identifier": identifier,
                },
                None,
            )
            .await?;
        Ok(result.deleted_count > 0)
    }

    pub async fn get_api_key_by_identifier(
        &self,
        identifier: &str,
    ) -> Result<Option<ApiKeyRow>, DbError> {
        let found = self
            .coll("api_keys")
            .find_one(doc! { "identifier": identifier }, None)
            .await?;
        Ok(found.as_ref().map(api_key_from_doc))
    }

    // ---------- Users ----------

    async fn all_users(&self) -> Result<Vec<UserRow>, DbError> {
        let docs = self.find_all("users", doc! {}).await?;
        let mut users: Vec<UserRow> = docs.iter().map(user_from_doc).collect();
        users.sort_by_key(|user| user.id);
        Ok(users)
    }

    pub async fn get_user_by_id(&self, id: u32) -> Result<Option<UserRow>, DbError> {
        let found = self
            .coll("users")
            .find_one(doc! { "_id": i64::from(id) }, None)
            .await?;
        Ok(found.as_ref().map(user_from_doc))
    }

    pub async fn get_user_by_email(&self, email: &str) -> Result<Option<UserRow>, DbError> {
        Ok(self
            .all_users()
            .await?
            .into_iter()
            .find(|user| eq_ci(&user.email, email)))
    }

    pub async fn get_user_by_login(&self, login: &str) -> Result<Option<UserRow>, DbError> {
        Ok(self.all_users().await?.into_iter().find(|user| {
            eq_ci(&user.email, login) || eq_ci(&user.username, &login.to_ascii_lowercase())
        }))
    }

    pub async fn create_user(&self, input: &NewUser) -> Result<UserRow, DbError> {
        let id = self.next_id("users").await?;
        let now = Utc::now();
        let user = UserRow {
            id,
            external_id: input.external_id.clone(),
            uuid: Uuid::new_v4().to_string(),
            username: input.username.clone(),
            email: input.email.clone(),
            name_first: input.name_first.clone(),
            name_last: input.name_last.clone(),
            password: input.password_hash.clone(),
            language: input.language.clone(),
            root_admin: input.root_admin,
            use_totp: false,
            totp_secret: None,
            avatar: None,
            created_at: Some(now),
            updated_at: Some(now),
        };
        self.coll("users").insert_one(user_to_doc(&user), None).await?;
        Ok(user)
    }

    pub async fn save_user(&self, user: &UserRow) -> Result<UserRow, DbError> {
        let mut updated = user.clone();
        updated.updated_at = Some(Utc::now());
        self.coll("users")
            .replace_one(doc! { "_id": i64::from(user.id) }, user_to_doc(&updated), None)
            .await?;
        Ok(updated)
    }

    pub async fn delete_user(&self, id: u32) -> Result<(), DbError> {
        self.coll("users")
            .delete_one(doc! { "_id": i64::from(id) }, None)
            .await?;
        Ok(())
    }

    pub async fn email_exists(&self, email: &str, ignore_id: Option<u32>) -> Result<bool, DbError> {
        Ok(self
            .all_users()
            .await?
            .iter()
            .any(|user| Some(user.id) != ignore_id && eq_ci(&user.email, email)))
    }

    pub async fn username_exists(
        &self,
        username: &str,
        ignore_id: Option<u32>,
    ) -> Result<bool, DbError> {
        Ok(self
            .all_users()
            .await?
            .iter()
            .any(|user| Some(user.id) != ignore_id && eq_ci(&user.username, username)))
    }

    pub async fn external_id_exists(
        &self,
        external_id: &str,
        ignore_id: Option<u32>,
    ) -> Result<bool, DbError> {
        Ok(self.all_users().await?.iter().any(|user| {
            Some(user.id) != ignore_id
                && user
                    .external_id
                    .as_deref()
                    .map(|value| eq_ci(value, external_id))
                    .unwrap_or(false)
        }))
    }

    pub async fn list_users(&self, filters: &UserFilters) -> Result<(Vec<UserRow>, u64), DbError> {
        let mut users = self.all_users().await?;
        users.retain(|user| {
            filters
                .email
                .as_deref()
                .map(|value| eq_ci(&user.email, value))
                .unwrap_or(true)
                && filters
                    .uuid
                    .as_deref()
                    .map(|value| user.uuid == value)
                    .unwrap_or(true)
                && filters
                    .username
                    .as_deref()
                    .map(|value| eq_ci(&user.username, value))
                    .unwrap_or(true)
                && filters
                    .external_id
                    .as_deref()
                    .map(|value| {
                        user.external_id
                            .as_deref()
                            .map(|item| eq_ci(item, value))
                            .unwrap_or(false)
                    })
                    .unwrap_or(true)
        });
        match filters.sort.as_str() {
            "-id" => users.sort_by(|a, b| b.id.cmp(&a.id)),
            "uuid" => users.sort_by(|a, b| a.uuid.cmp(&b.uuid)),
            "-uuid" => users.sort_by(|a, b| b.uuid.cmp(&a.uuid)),
            _ => users.sort_by_key(|user| user.id),
        }
        let total = users.len() as u64;
        let offset = filters.page.saturating_sub(1) as usize * filters.per_page as usize;
        let page = users
            .into_iter()
            .skip(offset)
            .take(filters.per_page as usize)
            .collect();
        Ok((page, total))
    }

    // ---------- Servers ----------

    async fn all_servers(&self) -> Result<Vec<ServerRow>, DbError> {
        let docs = self.find_all("servers", doc! {}).await?;
        let mut servers = Vec::with_capacity(docs.len());
        for item in docs {
            if let Some(row) = self.hydrate_server(Some(item)).await? {
                servers.push(row);
            }
        }
        servers.sort_by_key(|server| server.id);
        Ok(servers)
    }

    pub async fn list_client_servers(
        &self,
        user_id: u32,
        root_admin: bool,
        filters: &ClientServerFilters,
    ) -> Result<(Vec<ServerRow>, u64), DbError> {
        let subusers = self
            .find_all("subusers", doc! { "user_id": i64::from(user_id) })
            .await?;
        let subuser_server_ids: Vec<u32> = subusers.iter().map(|doc| b_u32(doc.get("server_id"))).collect();

        let mut servers = self.all_servers().await?;
        let access_type = filters.access_type.as_deref();
        servers.retain(|server| {
            let is_owner = server.owner_id == user_id;
            let is_subuser = subuser_server_ids.contains(&server.id);
            let has_access = is_owner || is_subuser;
            match access_type {
                Some("admin") => root_admin && !has_access,
                Some("admin-all") => root_admin,
                Some("owner") => is_owner,
                _ => root_admin || has_access,
            }
        });
        servers.retain(|server| {
            filters
                .uuid
                .as_deref()
                .map(|value| server.uuid == value)
                .unwrap_or(true)
                && filters
                    .name
                    .as_deref()
                    .map(|value| server.name == value)
                    .unwrap_or(true)
                && filters
                    .description
                    .as_deref()
                    .map(|value| server.description == value)
                    .unwrap_or(true)
                && filters
                    .external_id
                    .as_deref()
                    .map(|value| {
                        server
                            .external_id
                            .as_deref()
                            .map(|item| item == value)
                            .unwrap_or(false)
                    })
                    .unwrap_or(true)
                && filters
                    .search
                    .as_deref()
                    .map(|value| {
                        contains_ci(&server.name, value)
                            || contains_ci(&server.uuid, value)
                            || contains_ci(&server.uuid_short, value)
                            || server
                                .external_id
                                .as_deref()
                                .map(|item| contains_ci(item, value))
                                .unwrap_or(false)
                    })
                    .unwrap_or(true)
        });
        let total = servers.len() as u64;
        let offset = filters.page.saturating_sub(1) as usize * filters.per_page as usize;
        let page = servers
            .into_iter()
            .skip(offset)
            .take(filters.per_page as usize)
            .collect();
        Ok((page, total))
    }

    pub async fn list_app_servers(
        &self,
        filters: &AppServerFilters,
    ) -> Result<(Vec<ServerRow>, u64), DbError> {
        let mut servers = self.all_servers().await?;
        servers.retain(|server| {
            filters
                .uuid
                .as_deref()
                .map(|value| server.uuid == value)
                .unwrap_or(true)
                && filters
                    .uuid_short
                    .as_deref()
                    .map(|value| server.uuid_short == value)
                    .unwrap_or(true)
                && filters
                    .name
                    .as_deref()
                    .map(|value| server.name == value)
                    .unwrap_or(true)
                && filters
                    .description
                    .as_deref()
                    .map(|value| server.description == value)
                    .unwrap_or(true)
                && filters
                    .image
                    .as_deref()
                    .map(|value| server.image == value)
                    .unwrap_or(true)
                && filters
                    .external_id
                    .as_deref()
                    .map(|value| {
                        server
                            .external_id
                            .as_deref()
                            .map(|item| item == value)
                            .unwrap_or(false)
                    })
                    .unwrap_or(true)
                && filters
                    .search
                    .as_deref()
                    .map(|value| {
                        contains_ci(&server.uuid, value)
                            || contains_ci(&server.uuid_short, value)
                            || contains_ci(&server.name, value)
                            || contains_ci(&server.description, value)
                            || server
                                .external_id
                                .as_deref()
                                .map(|item| contains_ci(item, value))
                                .unwrap_or(false)
                    })
                    .unwrap_or(true)
        });
        match filters.sort.as_str() {
            "-id" => servers.sort_by(|a, b| b.id.cmp(&a.id)),
            "uuid" => servers.sort_by(|a, b| a.uuid.cmp(&b.uuid)),
            "-uuid" => servers.sort_by(|a, b| b.uuid.cmp(&a.uuid)),
            _ => servers.sort_by_key(|server| server.id),
        }
        let total = servers.len() as u64;
        let offset = filters.page.saturating_sub(1) as usize * filters.per_page as usize;
        let page = servers
            .into_iter()
            .skip(offset)
            .take(filters.per_page as usize)
            .collect();
        Ok((page, total))
    }

    pub async fn get_server_by_id(&self, id: u32) -> Result<Option<ServerRow>, DbError> {
        let found = self
            .coll("servers")
            .find_one(doc! { "_id": i64::from(id) }, None)
            .await?;
        self.hydrate_server(found).await
    }

    pub async fn get_server_by_identifier(
        &self,
        identifier: &str,
    ) -> Result<Option<ServerRow>, DbError> {
        let found = self
            .coll("servers")
            .find_one(
                doc! { "$or": [ { "uuid": identifier }, { "uuidShort": identifier } ] },
                None,
            )
            .await?;
        self.hydrate_server(found).await
    }

    pub async fn subuser_permissions(
        &self,
        server_id: u32,
        user_id: u32,
    ) -> Result<Option<String>, DbError> {
        let found = self
            .coll("subusers")
            .find_one(
                doc! { "server_id": i64::from(server_id), "user_id": i64::from(user_id) },
                None,
            )
            .await?;
        Ok(found.and_then(|doc| match doc.get("permissions") {
            Some(Bson::String(text)) => Some(text.clone()),
            Some(Bson::Array(items)) => {
                let list: Vec<String> = items
                    .iter()
                    .filter_map(|item| match item {
                        Bson::String(text) => Some(text.clone()),
                        _ => None,
                    })
                    .collect();
                Some(serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string()))
            }
            _ => None,
        }))
    }

    pub async fn is_server_accessible(
        &self,
        server: &ServerRow,
        user_id: u32,
        root_admin: bool,
    ) -> Result<bool, DbError> {
        if root_admin || server.owner_id == user_id {
            return Ok(true);
        }
        Ok(self.subuser_permissions(server.id, user_id).await?.is_some())
    }

    pub async fn list_allocations(&self, server_id: u32) -> Result<Vec<AllocationRow>, DbError> {
        let docs = self
            .find_all("allocations", doc! { "server_id": i64::from(server_id) })
            .await?;
        let mut rows: Vec<AllocationRow> = docs
            .iter()
            .map(|doc| AllocationRow {
                id: b_u32(doc.get("id").or_else(|| doc.get("_id"))),
                ip: b_string(doc.get("ip")),
                ip_alias: b_opt_string(doc.get("ip_alias")),
                port: b_u32(doc.get("port")) as u16,
                notes: b_opt_string(doc.get("notes")),
            })
            .collect();
        rows.sort_by_key(|row| row.id);
        Ok(rows)
    }

    pub async fn update_allocation_notes(&self, allocation_id: u32, server_id: u32, notes: Option<&str>) -> Result<(), DbError> {
        self.coll("allocations").update_one(
            doc! { "_id": i64::from(allocation_id), "server_id": i64::from(server_id) },
            doc! { "$set": { "notes": notes.map(|s| Bson::String(s.to_string())).unwrap_or(Bson::Null) } },
            None,
        ).await?;
        Ok(())
    }

    pub async fn set_primary_allocation(&self, server_id: u32, allocation_id: u32) -> Result<(), DbError> {
        self.coll("servers").update_one(
            doc! { "_id": i64::from(server_id) },
            doc! { "$set": { "allocation_id": i64::from(allocation_id) } },
            None,
        ).await?;
        Ok(())
    }

    pub async fn unassign_allocation(&self, server_id: u32, allocation_id: u32) -> Result<(), DbError> {
        self.coll("allocations").update_one(
            doc! { "_id": i64::from(allocation_id), "server_id": i64::from(server_id) },
            doc! { "$set": { "server_id": Bson::Null } },
            None,
        ).await?;
        Ok(())
    }

    pub async fn list_egg_variables(
        &self,
        server: &ServerRow,
        only_viewable: bool,
    ) -> Result<Vec<EggVariableRow>, DbError> {
        let mut variables = self
            .find_all("egg_variables", doc! { "egg_id": i64::from(server.egg_id) })
            .await?;
        variables.sort_by_key(|doc| (b_i64(doc.get("sort_order")), b_i64(doc.get("id").or_else(|| doc.get("_id")))));

        let overrides = self
            .find_all("server_variables", doc! { "server_id": i64::from(server.id) })
            .await?;
        let mut values = std::collections::HashMap::new();
        for item in overrides {
            values.insert(b_u32(item.get("variable_id")), b_opt_string(item.get("variable_value")));
        }

        let mut rows = Vec::new();
        for doc in variables {
            let user_viewable = b_bool(doc.get("user_viewable"));
            if only_viewable && !user_viewable {
                continue;
            }
            let id = b_u32(doc.get("id").or_else(|| doc.get("_id")));
            let server_value = values.get(&id).cloned().flatten();
            rows.push(EggVariableRow {
                id,
                name: b_string(doc.get("name")),
                description: b_string(doc.get("description")),
                env_variable: b_string(doc.get("env_variable")),
                default_value: b_string(doc.get("default_value")),
                user_viewable,
                user_editable: b_bool(doc.get("user_editable")),
                rules: b_string(doc.get("rules")),
                server_value: server_value.or_else(|| b_opt_string(doc.get("server_value"))),
            });
        }
        Ok(rows)
    }

    pub async fn list_egg_tags(&self, egg_id: u32) -> Result<Vec<String>, DbError> {
        let links = self
            .find_all(
                "taggables",
                doc! { "taggable_type": "egg", "kind": "egg", "taggable_id": i64::from(egg_id) },
            )
            .await?;
        let tag_ids: Vec<i64> = links.iter().map(|doc| b_i64(doc.get("tag_id"))).collect();
        if tag_ids.is_empty() {
            return Ok(Vec::new());
        }
        let tags = self
            .find_all("tags", doc! { "_id": { "$in": tag_ids } })
            .await?;
        let mut entries: Vec<(u32, String)> = tags
            .iter()
            .map(|doc| {
                (
                    b_u32(doc.get("id").or_else(|| doc.get("_id"))),
                    b_string(doc.get("slug")),
                )
            })
            .collect();
        entries.sort_by_key(|(id, _)| *id);
        Ok(entries.into_iter().map(|(_, slug)| slug).collect())
    }

    pub async fn delete_server(&self, server_id: u32) -> Result<(), DbError> {
        self.coll("subusers")
            .delete_many(doc! { "server_id": i64::from(server_id) }, None)
            .await?;
        self.coll("allocations")
            .update_many(
                doc! { "server_id": i64::from(server_id) },
                doc! { "$set": { "server_id": Bson::Null } },
                None,
            )
            .await?;
        self.coll("servers")
            .delete_one(doc! { "_id": i64::from(server_id) }, None)
            .await?;
        Ok(())
    }

    // ---------- Locations ----------

    pub async fn list_locations(
        &self,
        page: u32,
        per_page: u32,
    ) -> Result<(Vec<LocationRow>, u64), DbError> {
        let docs = self.find_all("locations", doc! {}).await?;
        let mut items: Vec<LocationRow> = docs.iter().map(location_from_doc).collect();
        items.sort_by_key(|item| item.id);
        let total = items.len() as u64;
        let offset = page.saturating_sub(1) as usize * per_page as usize;
        Ok((
            items
                .into_iter()
                .skip(offset)
                .take(per_page as usize)
                .collect(),
            total,
        ))
    }

    pub async fn get_location(&self, id: u32) -> Result<Option<LocationRow>, DbError> {
        let found = self
            .coll("locations")
            .find_one(doc! { "_id": i64::from(id) }, None)
            .await?;
        Ok(found.as_ref().map(location_from_doc))
    }

    pub async fn create_location(
        &self,
        short: &str,
        long: Option<&str>,
    ) -> Result<LocationRow, DbError> {
        let id = self.next_id("locations").await?;
        let now = Utc::now();
        let location = LocationRow {
            id,
            short: short.to_string(),
            long: long.map(|value| value.to_string()),
            created_at: Some(now),
            updated_at: Some(now),
        };
        let doc = doc! {
            "_id": i64::from(id),
            "id": i64::from(id),
            "short": &location.short,
            "long": opt_string(&location.long),
            "created_at": opt_date(location.created_at),
            "updated_at": opt_date(location.updated_at),
        };
        self.coll("locations").insert_one(doc, None).await?;
        Ok(location)
    }

    pub async fn save_location(&self, location: &LocationRow) -> Result<LocationRow, DbError> {
        let now = Utc::now();
        self.coll("locations")
            .update_one(
                doc! { "_id": i64::from(location.id) },
                doc! { "$set": {
                    "short": &location.short,
                    "long": opt_string(&location.long),
                    "updated_at": opt_date(Some(now)),
                }},
                None,
            )
            .await?;
        let mut updated = location.clone();
        updated.updated_at = Some(now);
        Ok(updated)
    }

    pub async fn delete_location(&self, id: u32) -> Result<(), DbError> {
        self.coll("locations")
            .delete_one(doc! { "_id": i64::from(id) }, None)
            .await?;
        Ok(())
    }

    // ---------- Nodes ----------

    async fn server_sums(&self, node_id: Option<u32>) -> Result<std::collections::HashMap<u32, (u64, u64)>, DbError> {
        let filter = match node_id {
            Some(id) => doc! { "node_id": i64::from(id) },
            None => doc! {},
        };
        let servers = self.find_all("servers", filter).await?;
        let mut sums: std::collections::HashMap<u32, (u64, u64)> = std::collections::HashMap::new();
        for server in servers {
            let entry = sums.entry(b_u32(server.get("node_id"))).or_insert((0, 0));
            entry.0 += u64::from(b_u32(server.get("memory")));
            entry.1 += u64::from(b_u32(server.get("disk")));
        }
        Ok(sums)
    }

    pub async fn list_nodes(&self, page: u32, per_page: u32) -> Result<(Vec<NodeRow>, u64), DbError> {
        let docs = self.find_all("nodes", doc! {}).await?;
        let sums = self.server_sums(None).await?;
        let mut items: Vec<NodeRow> = docs
            .iter()
            .map(|doc| {
                let id = b_u32(doc.get("id").or_else(|| doc.get("_id")));
                let (memory, disk) = sums.get(&id).copied().unwrap_or((0, 0));
                node_from_doc(doc, memory, disk)
            })
            .collect();
        items.sort_by_key(|item| item.id);
        let total = items.len() as u64;
        let offset = page.saturating_sub(1) as usize * per_page as usize;
        Ok((
            items
                .into_iter()
                .skip(offset)
                .take(per_page as usize)
                .collect(),
            total,
        ))
    }

    pub async fn get_node_by_token_id(&self, token_id: &str) -> Result<Option<NodeRow>, DbError> {
        let found = self.coll("nodes").find_one(doc! { "daemon_token_id": token_id }, None).await?;
        match found {
            Some(doc) => {
                let id = b_u32(doc.get("id").or_else(|| doc.get("_id")));
                let sums = self.server_sums(Some(id)).await?;
                let (memory, disk) = sums.get(&id).copied().unwrap_or((0, 0));
                Ok(Some(node_from_doc(&doc, memory, disk)))
            }
            None => Ok(None),
        }
    }

    pub async fn get_node(&self, id: u32) -> Result<Option<NodeRow>, DbError> {
        let found = self
            .coll("nodes")
            .find_one(doc! { "_id": i64::from(id) }, None)
            .await?;
        match found {
            Some(doc) => {
                let sums = self.server_sums(Some(id)).await?;
                let (memory, disk) = sums.get(&id).copied().unwrap_or((0, 0));
                Ok(Some(node_from_doc(&doc, memory, disk)))
            }
            None => Ok(None),
        }
    }


    pub async fn create_node(&self, input: &crate::db::nodes::NodeCreate) -> Result<NodeRow, DbError> {
        let id = self.next_id("nodes").await?;
        let now = Utc::now();
        let doc = doc! {
            "_id": i64::from(id),
            "id": i64::from(id),
            "uuid": uuid::Uuid::new_v4().to_string(),
            "public": i64::from(u8::from(input.public)),
            "name": &input.name,
            "description": opt_string(&input.description),
            "location_id": i64::from(input.location_id),
            "fqdn": &input.fqdn,
            "scheme": &input.scheme,
            "behind_proxy": i64::from(i8::from(input.behind_proxy)),
            "maintenance_mode": i64::from(i8::from(input.maintenance_mode)),
            "memory": i64::from(input.memory),
            "memory_overallocate": i64::from(input.memory_overallocate),
            "disk": i64::from(input.disk),
            "disk_overallocate": i64::from(input.disk_overallocate),
            "upload_size": i64::from(input.upload_size),
            "daemon_base": &input.daemon_base,
            "daemonSFTP": i64::from(input.daemon_sftp),
            "daemonListen": i64::from(input.daemon_listen),
            "daemon_token_id": &input.daemon_token_id,
            "daemon_token": &input.daemon_token,
            "created_at": opt_date(Some(now)),
            "updated_at": opt_date(Some(now)),
        };
        self.coll("nodes").insert_one(doc, None).await?;
        let sums = self.server_sums(Some(id)).await?;
        let (memory, disk) = sums.get(&id).copied().unwrap_or((0, 0));
        let found = self.coll("nodes").find_one(doc! { "_id": i64::from(id) }, None).await?.unwrap();
        Ok(node_from_doc(&found, memory, disk))
    }

    pub async fn save_node(&self, node: &NodeRow) -> Result<NodeRow, DbError> {
        let now = Utc::now();
        self.coll("nodes").update_one(
            doc! { "_id": i64::from(node.id) },
            doc! { "$set": {
                "public": i64::from(u8::from(node.public)),
                "name": &node.name,
                "description": opt_string(&node.description),
                "location_id": i64::from(node.location_id),
                "fqdn": &node.fqdn,
                "scheme": &node.scheme,
                "behind_proxy": i64::from(i8::from(node.behind_proxy)),
                "maintenance_mode": i64::from(i8::from(node.maintenance_mode)),
                "memory": i64::from(node.memory),
                "memory_overallocate": i64::from(node.memory_overallocate),
                "disk": i64::from(node.disk),
                "disk_overallocate": i64::from(node.disk_overallocate),
                "upload_size": i64::from(node.upload_size),
                "daemon_base": &node.daemon_base,
                "daemonSFTP": i64::from(node.daemon_sftp),
                "daemonListen": i64::from(node.daemon_listen),
                "daemon_token_id": &node.daemon_token_id,
                "daemon_token": &node.daemon_token,
                "updated_at": opt_date(Some(now)),
            }},
            None,
        ).await?;
        let sums = self.server_sums(Some(node.id)).await?;
        let (memory, disk) = sums.get(&node.id).copied().unwrap_or((0, 0));
        let found = self.coll("nodes").find_one(doc! { "_id": i64::from(node.id) }, None).await?.unwrap();
        let mut updated = node_from_doc(&found, memory, disk);
        updated.updated_at = Some(now);
        Ok(updated)
    }

    pub async fn delete_node(&self, id: u32) -> Result<(), DbError> {
        self.coll("nodes").delete_one(doc! { "_id": i64::from(id) }, None).await?;
        Ok(())
    }

    pub async fn count_servers_by_node(&self, node_id: u32) -> Result<u64, DbError> {
        let count = self.coll("servers").count_documents(doc! { "node_id": i64::from(node_id) }, None).await?;
        Ok(count)
    }


    pub async fn create_allocation(&self, node_id: u32, ip: &str, ip_alias: Option<&str>, port: u16) -> Result<AppAllocationRow, DbError> {
        let id = self.next_id("allocations").await?;
        let doc = doc! {
            "_id": i64::from(id),
            "id": i64::from(id),
            "node_id": i64::from(node_id),
            "ip": ip,
            "ip_alias": opt_string(&ip_alias.map(|s| s.to_string())),
            "port": i64::from(port),
            "notes": Bson::Null,
            "server_id": Bson::Null,
        };
        self.coll("allocations").insert_one(doc, None).await?;
        Ok(AppAllocationRow { id, ip: ip.to_string(), ip_alias: ip_alias.map(|s| s.to_string()), port, notes: None, server_id: None })
    }

    pub async fn delete_allocation(&self, id: u32) -> Result<(), DbError> {
        self.coll("allocations").delete_one(doc! { "_id": i64::from(id) }, None).await?;
        Ok(())
    }


    pub async fn get_allocation(&self, id: u32) -> Result<Option<AppAllocationRow>, DbError> {
        if let Some(doc) = self.coll("allocations").find_one(doc! { "_id": i64::from(id) }, None).await? {
            Ok(Some(AppAllocationRow {
                id: b_u32(doc.get("id").or_else(|| doc.get("_id"))),
                ip: b_string(doc.get("ip")),
                ip_alias: b_opt_string(doc.get("ip_alias")),
                port: b_u32(doc.get("port")) as u16,
                notes: b_opt_string(doc.get("notes")),
                server_id: doc.get("server_id").and_then(|v| if v.as_null().is_some() { None } else { Some(b_u32(Some(v))) }),
            }))
        } else { Ok(None) }
    }

    // ---------- Application eggs and tags ----------

    pub async fn list_eggs(
        &self,
        filters: &super::application::EggFilters,
        page: u32,
        per_page: u32,
    ) -> Result<(Vec<EggRow>, u64), DbError> {
        let docs = self.find_all("eggs", doc! {}).await?;
        let mut eggs: Vec<EggRow> = docs.iter().map(egg_from_doc).collect();
        if let Some(tag) = &filters.tag {
            let tag_docs = self.find_all("tags", doc! { "slug": tag.clone() }).await?;
            let tag_ids: Vec<i64> = tag_docs
                .iter()
                .filter_map(|doc| {
                    match doc.get("id").or_else(|| doc.get("_id")) {
                        Some(Bson::Int32(n)) => Some(i64::from(*n)),
                        Some(Bson::Int64(n)) => Some(*n),
                        Some(Bson::Double(n)) => Some(*n as i64),
                        _ => None,
                    }
                })
                .collect();
            let tags_docs = self.find_all("taggables", doc! { "taggable_type": "egg" }).await?;
            let egg_ids: std::collections::HashSet<u32> = tags_docs
                .iter()
                .filter(|doc| {
                    b_string(doc.get("kind")) == "egg"
                        && tag_ids.contains(&b_i64(doc.get("tag_id")))
                })
                .map(|doc| b_u32(doc.get("taggable_id")))
                .collect();
            eggs.retain(|egg| egg_ids.contains(&egg.id));
        }
        if let Some(name) = &filters.name {
            let needle = name.to_lowercase();
            eggs.retain(|egg| egg.name.to_lowercase().contains(&needle));
        }
        match filters.sort.as_deref() {
            Some("-name") => eggs.sort_by(|a, b| b.name.cmp(&a.name)),
            Some("name") => eggs.sort_by(|a, b| a.name.cmp(&b.name)),
            Some("-id") => eggs.sort_by(|a, b| b.id.cmp(&a.id)),
            _ => eggs.sort_by_key(|egg| egg.id),
        }
        let total = eggs.len() as u64;
        let start = (u64::from(page.saturating_sub(1)) * u64::from(per_page)) as usize;
        let items = eggs.into_iter().skip(start).take(per_page as usize).collect();
        Ok((items, total))
    }

    pub async fn get_egg(&self, id: u32) -> Result<Option<EggRow>, DbError> {
        let found = self.coll("eggs").find_one(doc! { "_id": i64::from(id) }, None).await?;
        Ok(found.as_ref().map(egg_from_doc))
    }

    pub async fn egg_variables(&self, egg_id: u32) -> Result<Vec<AppEggVariableRow>, DbError> {
        let docs = self.find_all("egg_variables", doc! { "egg_id": i64::from(egg_id) }).await?;
        let mut list: Vec<AppEggVariableRow> = docs
            .iter()
            .map(|doc| AppEggVariableRow {
                id: b_u32(doc.get("id").or_else(|| doc.get("_id"))),
                egg_id: b_u32(doc.get("egg_id")),
                name: b_string(doc.get("name")),
                description: b_string(doc.get("description")),
                env_variable: b_string(doc.get("env_variable")),
                default_value: b_string(doc.get("default_value")),
                user_viewable: b_bool(doc.get("user_viewable")),
                user_editable: b_bool(doc.get("user_editable")),
                rules: b_string(doc.get("rules")),
                sort_order: match doc.get("sort_order") {
                    Some(Bson::Int32(n)) => Some(*n),
                    Some(Bson::Int64(n)) => Some(*n as i32),
                    _ => None,
                },
                created_at: b_date(doc.get("created_at")),
                updated_at: b_date(doc.get("updated_at")),
            })
            .collect();
        list.sort_by(|a, b| {
            a.sort_order
                .unwrap_or(0)
                .cmp(&b.sort_order.unwrap_or(0))
                .then(a.id.cmp(&b.id))
        });
        Ok(list)
    }

    pub async fn egg_tag_rows(&self, egg_id: u32) -> Result<Vec<TagRow>, DbError> {
        let links = self
            .find_all(
                "taggables",
                doc! { "taggable_type": "egg", "kind": "egg", "taggable_id": i64::from(egg_id) },
            )
            .await?;
        let mut tags = Vec::new();
        for link in links {
            let tag_id = b_i64(link.get("tag_id"));
            if let Some(found) = self.coll("tags").find_one(doc! { "_id": tag_id }, None).await? {
                tags.push(tag_from_doc(&found));
            }
        }
        tags.sort_by_key(|tag| tag.id);
        Ok(tags)
    }

    pub async fn list_tags(
        &self,
        filters: &super::application::TagFilters,
        page: u32,
        per_page: u32,
    ) -> Result<(Vec<TagRow>, u64), DbError> {
        let docs = self.find_all("tags", doc! {}).await?;
        let mut tags: Vec<TagRow> = docs.iter().map(tag_from_doc).collect();
        if let Some(name) = &filters.name {
            let needle = name.to_lowercase();
            tags.retain(|tag| tag.name.to_lowercase().contains(&needle));
        }
        if let Some(slug) = &filters.slug {
            let needle = slug.to_lowercase();
            tags.retain(|tag| tag.slug.to_lowercase().contains(&needle));
        }
        if let Some(legacy) = &filters.legacy_nest_id {
            match legacy.trim().parse::<u32>() {
                Ok(value) => tags.retain(|tag| tag.legacy_nest_id == Some(value)),
                Err(_) => tags.clear(),
            }
        }
        match filters.sort.as_deref() {
            Some("-name") => tags.sort_by(|a, b| b.name.cmp(&a.name)),
            Some("name") => tags.sort_by(|a, b| a.name.cmp(&b.name)),
            Some("-slug") => tags.sort_by(|a, b| b.slug.cmp(&a.slug)),
            Some("slug") => tags.sort_by(|a, b| a.slug.cmp(&b.slug)),
            Some("-id") => tags.sort_by(|a, b| b.id.cmp(&a.id)),
            _ => tags.sort_by_key(|tag| tag.id),
        }
        let total = tags.len() as u64;
        let start = (u64::from(page.saturating_sub(1)) * u64::from(per_page)) as usize;
        let items = tags.into_iter().skip(start).take(per_page as usize).collect();
        Ok((items, total))
    }

    pub async fn get_tag(&self, id: u32) -> Result<Option<TagRow>, DbError> {
        let found = self.coll("tags").find_one(doc! { "_id": i64::from(id) }, None).await?;
        Ok(found.as_ref().map(tag_from_doc))
    }

    pub async fn tag_eggs(&self, tag_id: u32) -> Result<Vec<EggRow>, DbError> {
        let links = self
            .find_all(
                "taggables",
                doc! { "tag_id": i64::from(tag_id), "taggable_type": "egg", "kind": "egg" },
            )
            .await?;
        let mut eggs = Vec::new();
        for link in links {
            let egg_id = b_i64(link.get("taggable_id"));
            if let Some(found) = self.coll("eggs").find_one(doc! { "_id": egg_id }, None).await? {
                eggs.push(egg_from_doc(&found));
            }
        }
        eggs.sort_by_key(|egg| egg.id);
        Ok(eggs)
    }

    pub async fn tag_nodes(&self, tag_id: u32) -> Result<Vec<NodeRow>, DbError> {
        let links = self
            .find_all(
                "taggables",
                doc! { "tag_id": i64::from(tag_id), "taggable_type": "node" },
            )
            .await?;
        let sums = self.server_sums(None).await?;
        let mut nodes = Vec::new();
        for link in links {
            let node_id = b_i64(link.get("taggable_id"));
            if let Some(doc) = self.coll("nodes").find_one(doc! { "_id": node_id }, None).await? {
                let (sum_memory, sum_disk) = sums.get(&(node_id as u32)).copied().unwrap_or((0, 0));
                nodes.push(node_from_doc(&doc, sum_memory, sum_disk));
            }
        }
        nodes.sort_by_key(|node| node.id);
        Ok(nodes)
    }

    pub async fn get_user_by_external_id(&self, external_id: &str) -> Result<Option<UserRow>, DbError> {
        let found = self
            .coll("users")
            .find_one(doc! { "external_id": external_id }, None)
            .await?;
        Ok(found.as_ref().map(user_from_doc))
    }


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
        _environment: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<ServerRow, DbError> {
        let alloc = self.coll("allocations").find_one(doc! { "_id": i64::from(allocation_id) }, None).await?.unwrap();
        let node_id = b_u32(alloc.get("node_id"));
        let id = self.next_id("servers").await?;
        let now = Utc::now();
        let uuid = uuid::Uuid::new_v4().to_string();
        let doc = doc! {
            "_id": i64::from(id),
            "id": i64::from(id),
            "external_id": opt_string(&external_id),
            "uuid": uuid.clone(),
            "uuidShort": uuid[..8].to_string(),
            "node_id": i64::from(node_id),
            "name": name,
            "description": description,
            "status": "installing",
            "skip_scripts": i64::from(i8::from(skip_scripts)),
            "owner_id": i64::from(owner_id),
            "memory": i64::from(memory),
            "swap": i64::from(swap),
            "disk": i64::from(disk),
            "io": i64::from(io),
            "cpu": i64::from(cpu),
            "threads": opt_string(&threads),
            "oom_disabled": i64::from(i8::from(oom_disabled)),
            "allocation_id": i64::from(allocation_id),
            "egg_id": i64::from(egg_id),
            "startup": startup,
            "image": image,
            "database_limit": i64::from(database_limit),
            "allocation_limit": i64::from(allocation_limit),
            "backup_limit": i64::from(backup_limit),
            "created_at": opt_date(Some(now)),
            "updated_at": opt_date(Some(now)),
        };
        self.coll("servers").insert_one(doc, None).await?;

        let mut ids = vec![allocation_id];
        ids.extend_from_slice(allocation_additional);
        for aid in ids {
            self.coll("allocations").update_one(doc! { "_id": i64::from(aid) }, doc! { "$set": { "server_id": i64::from(id) } }, None).await?;
        }

        // egg variables: fetch from eggs collection? store defaults not implemented for mongo; skip env
        self.get_server_by_id(id).await?.ok_or(DbError::Other("not found".into()))
    }

    pub async fn save_server(&self, server: &ServerRow) -> Result<ServerRow, DbError> {
        let now = Utc::now();
        self.coll("servers").update_one(
            doc! { "_id": i64::from(server.id) },
            doc! { "$set": {
                "external_id": opt_string(&server.external_id),
                "name": &server.name,
                "description": &server.description,
                "status": opt_string(&server.status),
                "skip_scripts": i64::from(i8::from(server.skip_scripts)),
                "owner_id": i64::from(server.owner_id),
                "memory": i64::from(server.memory),
                "swap": i64::from(server.swap),
                "disk": i64::from(server.disk),
                "io": i64::from(server.io),
                "cpu": i64::from(server.cpu),
                "threads": opt_string(&server.threads),
                "oom_disabled": i64::from(i8::from(server.oom_disabled)),
                "allocation_id": i64::from(server.allocation_id),
                "egg_id": i64::from(server.egg_id),
                "startup": &server.startup,
                "image": &server.image,
                "database_limit": server.database_limit.map(|v| i64::from(v)),
                "allocation_limit": server.allocation_limit.map(|v| i64::from(v)),
                "backup_limit": i64::from(server.backup_limit),
                "updated_at": opt_date(Some(now)),
            }},
            None,
        ).await?;
        self.get_server_by_id(server.id).await?.ok_or(DbError::Other("not found".into()))
    }


    pub async fn list_server_databases(&self, server_id: u32) -> Result<Vec<crate::models::ServerDatabaseRow>, DbError> {
        let docs = self.find_all("databases", doc! { "server_id": i64::from(server_id) }).await?;
        let mut out = Vec::new();
        for d in docs {
            out.push(crate::models::ServerDatabaseRow {
                id: b_u32(d.get("id").or_else(|| d.get("_id"))),
                server_id: b_u32(d.get("server_id")),
                database_host_id: b_u32(d.get("database_host_id")),
                database: b_string(d.get("database")),
                username: b_string(d.get("username")),
                remote: b_string(d.get("remote")),
                password: b_string(d.get("password")),
                max_connections: b_i64(d.get("max_connections")) as i32,
                created_at: b_date(d.get("created_at")),
                updated_at: b_date(d.get("updated_at")),
            });
        }
        Ok(out)
    }

    pub async fn get_server_database(&self, id: u32) -> Result<Option<crate::models::ServerDatabaseRow>, DbError> {
        if let Some(d) = self.coll("databases").find_one(doc! { "_id": i64::from(id) }, None).await? {
            Ok(Some(crate::models::ServerDatabaseRow {
                id: b_u32(d.get("id").or_else(|| d.get("_id"))),
                server_id: b_u32(d.get("server_id")),
                database_host_id: b_u32(d.get("database_host_id")),
                database: b_string(d.get("database")),
                username: b_string(d.get("username")),
                remote: b_string(d.get("remote")),
                password: b_string(d.get("password")),
                max_connections: b_i64(d.get("max_connections")) as i32,
                created_at: b_date(d.get("created_at")),
                updated_at: b_date(d.get("updated_at")),
            }))
        } else { Ok(None) }
    }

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
        let id = self.next_id("databases").await?;
        let now = Utc::now();
        let doc = doc! {
            "_id": i64::from(id),
            "id": i64::from(id),
            "server_id": i64::from(server_id),
            "database_host_id": i64::from(host_id),
            "database": database,
            "username": username,
            "remote": remote,
            "password": password_encrypted,
            "max_connections": i64::from(max_connections),
            "created_at": opt_date(Some(now)),
            "updated_at": opt_date(Some(now)),
        };
        self.coll("databases").insert_one(doc, None).await?;
        self.get_server_database(id).await?.ok_or(DbError::Other("not found".into()))
    }

    pub async fn delete_server_database(&self, id: u32) -> Result<(), DbError> {
        self.coll("databases").delete_one(doc! { "_id": i64::from(id) }, None).await?;
        Ok(())
    }

    pub async fn reset_server_database_password(&self, id: u32, password_encrypted: &str) -> Result<(), DbError> {
        self.coll("databases").update_one(doc! { "_id": i64::from(id) }, doc! { "$set": { "password": password_encrypted, "updated_at": opt_date(Some(Utc::now())) } }, None).await?;
        Ok(())
    }

    pub async fn get_server_by_external_id(
        &self,
        external_id: &str,
    ) -> Result<Option<ServerRow>, DbError> {
        let found = self
            .coll("servers")
            .find_one(doc! { "external_id": external_id }, None)
            .await?;
        self.hydrate_server(found).await
    }

    pub async fn node_allocations(
        &self,
        node_id: u32,
        page: u32,
        per_page: u32,
    ) -> Result<(Vec<AppAllocationRow>, u64), DbError> {
        let docs = self.find_all("allocations", doc! { "node_id": i64::from(node_id) }).await?;
        let mut list: Vec<AppAllocationRow> = docs
            .iter()
            .map(|doc| AppAllocationRow {
                id: b_u32(doc.get("id").or_else(|| doc.get("_id"))),
                ip: b_string(doc.get("ip")),
                ip_alias: b_opt_string(doc.get("ip_alias")),
                port: b_u32(doc.get("port")) as u16,
                notes: b_opt_string(doc.get("notes")),
                server_id: opt_u32(doc.get("server_id")),
            })
            .collect();
        list.sort_by_key(|row| row.id);
        let total = list.len() as u64;
        let start = (u64::from(page.saturating_sub(1)) * u64::from(per_page)) as usize;
        let items = list.into_iter().skip(start).take(per_page as usize).collect();
        Ok((items, total))
    }

    // ---------- Client subusers and schedules ----------

    pub async fn list_subusers(&self, server_id: u32) -> Result<Vec<SubuserRow>, DbError> {
        let mut docs = self
            .find_all("subusers", doc! { "server_id": i64::from(server_id) })
            .await?;
        docs.sort_by_key(|doc| b_u32(doc.get("id").or_else(|| doc.get("_id"))));
        let mut list = Vec::new();
        for doc in docs {
            let user_id = b_i64(doc.get("user_id"));
            let Some(user_doc) = self.coll("users").find_one(doc! { "_id": user_id }, None).await?
            else {
                continue;
            };
            let raw_permissions = b_string(doc.get("permissions"));
            let permissions = serde_json::from_str::<Vec<String>>(&raw_permissions).unwrap_or_default();
            list.push(SubuserRow {
                user: user_from_doc(&user_doc),
                permissions,
            });
        }
        Ok(list)
    }

    pub async fn list_schedules(&self, server_id: u32) -> Result<Vec<ScheduleRow>, DbError> {
        let docs = self
            .find_all("schedules", doc! { "server_id": i64::from(server_id) })
            .await?;
        let mut list: Vec<ScheduleRow> = docs.iter().map(schedule_from_doc).collect();
        list.sort_by_key(|row| row.id);
        Ok(list)
    }

    pub async fn get_schedule(&self, server_id: u32, schedule_id: u32) -> Result<Option<ScheduleRow>, DbError> {
        let found = self
            .coll("schedules")
            .find_one(
                doc! { "_id": i64::from(schedule_id), "server_id": i64::from(server_id) },
                None,
            )
            .await?;
        Ok(found.as_ref().map(schedule_from_doc))
    }

    pub async fn list_tasks(&self, schedule_id: u32) -> Result<Vec<TaskRow>, DbError> {
        let docs = self
            .find_all("tasks", doc! { "schedule_id": i64::from(schedule_id) })
            .await?;
        let mut list: Vec<TaskRow> = docs.iter().map(task_from_doc).collect();
        list.sort_by(|a, b| a.sequence_id.cmp(&b.sequence_id).then(a.id.cmp(&b.id)));
        Ok(list)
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
        let id = self.next_id("schedules").await?;
        let now = chrono::Utc::now();
        let next_run = crate::cron_util::next_run(minute, hour, day_of_month, month, day_of_week).ok();
        let doc = doc! {
            "_id": i64::from(id),
            "id": i64::from(id),
            "server_id": i64::from(server_id),
            "name": name,
            "cron_minute": minute,
            "cron_hour": hour,
            "cron_day_of_month": day_of_month,
            "cron_month": month,
            "cron_day_of_week": day_of_week,
            "is_active": is_active,
            "is_processing": false,
            "only_when_online": only_when_online,
            "last_run_at": Bson::Null,
            "next_run_at": next_run.map(|dt| Bson::DateTime(mongodb::bson::DateTime::from_chrono(dt))).unwrap_or(Bson::Null),
            "created_at": Bson::DateTime(mongodb::bson::DateTime::from_chrono(now)),
            "updated_at": Bson::DateTime(mongodb::bson::DateTime::from_chrono(now)),
        };
        self.coll("schedules").insert_one(doc, None).await?;
        self.get_schedule(server_id, id).await?.ok_or_else(|| DbError::Other("schedule not found".into()))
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
        let now = chrono::Utc::now();
        let next_run = crate::cron_util::next_run(minute, hour, day_of_month, month, day_of_week).ok();
        self.coll("schedules").update_one(
            doc! { "_id": i64::from(schedule_id), "server_id": i64::from(server_id) },
            doc! { "$set": {
                "name": name,
                "cron_minute": minute,
                "cron_hour": hour,
                "cron_day_of_month": day_of_month,
                "cron_month": month,
                "cron_day_of_week": day_of_week,
                "is_active": is_active,
                "only_when_online": only_when_online,
                "next_run_at": next_run.map(|dt| Bson::DateTime(mongodb::bson::DateTime::from_chrono(dt))).unwrap_or(Bson::Null),
                "updated_at": Bson::DateTime(mongodb::bson::DateTime::from_chrono(now)),
            }},
            None,
        ).await?;
        self.get_schedule(server_id, schedule_id).await?.ok_or_else(|| DbError::Other("schedule not found".into()))
    }

    pub async fn delete_schedule(&self, schedule_id: u32, server_id: u32) -> Result<(), DbError> {
        self.coll("tasks").delete_many(doc! { "schedule_id": i64::from(schedule_id) }, None).await?;
        self.coll("schedules").delete_one(doc! { "_id": i64::from(schedule_id), "server_id": i64::from(server_id) }, None).await?;
        Ok(())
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
        let id = self.next_id("tasks").await?;
        let now = chrono::Utc::now();
        let doc = doc! {
            "_id": i64::from(id),
            "id": i64::from(id),
            "schedule_id": i64::from(schedule_id),
            "sequence_id": i64::from(sequence_id),
            "action": action,
            "payload": payload,
            "time_offset": i64::from(time_offset),
            "is_queued": false,
            "continue_on_failure": continue_on_failure,
            "created_at": Bson::DateTime(mongodb::bson::DateTime::from_chrono(now)),
            "updated_at": Bson::DateTime(mongodb::bson::DateTime::from_chrono(now)),
        };
        self.coll("tasks").insert_one(doc, None).await?;
        Ok(TaskRow {
            id,
            schedule_id,
            sequence_id,
            action: action.to_string(),
            payload: payload.to_string(),
            time_offset,
            is_queued: false,
            continue_on_failure,
            created_at: Some(now),
            updated_at: Some(now),
        })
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
        let now = chrono::Utc::now();
        self.coll("tasks").update_one(
            doc! { "_id": i64::from(task_id), "schedule_id": i64::from(schedule_id) },
            doc! { "$set": {
                "sequence_id": i64::from(sequence_id),
                "action": action,
                "payload": payload,
                "time_offset": i64::from(time_offset),
                "continue_on_failure": continue_on_failure,
                "updated_at": Bson::DateTime(mongodb::bson::DateTime::from_chrono(now)),
            }},
            None,
        ).await?;
        // fetch
        let doc = self.coll("tasks").find_one(doc! { "_id": i64::from(task_id) }, None).await?
            .ok_or_else(|| DbError::Other("task not found".into()))?;
        Ok(task_from_doc(&doc))
    }

    pub async fn delete_task(&self, task_id: u32, schedule_id: u32) -> Result<(), DbError> {
        self.coll("tasks").delete_one(doc! { "_id": i64::from(task_id), "schedule_id": i64::from(schedule_id) }, None).await?;
        Ok(())
    }

    pub async fn create_subuser(&self, server_id: u32, user_id: u32, permissions: &[String]) -> Result<(), DbError> {
        let perms = serde_json::to_string(permissions).unwrap_or_else(|_| "[]".to_string());
        let id = self.next_id("subusers").await?;
        let doc = doc! {
            "_id": i64::from(id),
            "id": i64::from(id),
            "server_id": i64::from(server_id),
            "user_id": i64::from(user_id),
            "permissions": perms,
            "created_at": Bson::DateTime(mongodb::bson::DateTime::from_chrono(chrono::Utc::now())),
            "updated_at": Bson::DateTime(mongodb::bson::DateTime::from_chrono(chrono::Utc::now())),
        };
        self.coll("subusers").insert_one(doc, None).await?;
        Ok(())
    }

    pub async fn update_subuser(&self, server_id: u32, user_id: u32, permissions: &[String]) -> Result<(), DbError> {
        let perms = serde_json::to_string(permissions).unwrap_or_else(|_| "[]".to_string());
        self.coll("subusers").update_one(
            doc! { "server_id": i64::from(server_id), "user_id": i64::from(user_id) },
            doc! { "$set": { "permissions": perms } },
            None,
        ).await?;
        Ok(())
    }

    pub async fn delete_subuser(&self, server_id: u32, user_id: u32) -> Result<(), DbError> {
        self.coll("subusers").delete_one(doc! { "server_id": i64::from(server_id), "user_id": i64::from(user_id) }, None).await?;
        Ok(())
    }

    pub async fn update_server_variable(&self, server_id: u32, variable_id: u32, value: &str) -> Result<(), DbError> {
        self.coll("server_variables").delete_many(doc! { "server_id": i64::from(server_id), "variable_id": i64::from(variable_id) }, None).await?;
        let now = chrono::Utc::now();
        let doc = doc! {
            "server_id": i64::from(server_id),
            "variable_id": i64::from(variable_id),
            "variable_value": value,
            "created_at": Bson::DateTime(mongodb::bson::DateTime::from_chrono(now)),
            "updated_at": Bson::DateTime(mongodb::bson::DateTime::from_chrono(now)),
        };
        self.coll("server_variables").insert_one(doc, None).await?;
        Ok(())
    }

    // ---------- Migration helpers ----------

    /// Insert a raw JSON-derived document, converting ISO date strings to BSON dates.
    pub async fn import_document(
        &self,
        collection: &str,
        doc: &mut Document,
        date_fields: &[&str],
    ) -> Result<(), DbError> {
        for field in date_fields {
            if let Some(value) = doc.get(field).cloned() {
                if let Bson::String(text) = value {
                    if let Some(date) = parse_date_string(&text) {
                        doc.insert(*field, Bson::DateTime(mongodb::bson::DateTime::from_chrono(date)));
                    }
                }
            }
        }
        self.coll(collection).insert_one(doc.clone(), None).await?;
        Ok(())
    }

    pub async fn drop_collection(&self, collection: &str) -> Result<(), DbError> {
        let _ = self.coll(collection).drop(None).await;
        Ok(())
    }

    pub async fn set_counter(&self, name: &str, seq: u32) -> Result<(), DbError> {
        let options = FindOneAndUpdateOptions::builder()
            .upsert(true)
            .return_document(ReturnDocument::After)
            .build();
        self.coll("counters")
            .find_one_and_update(
                doc! { "_id": name },
                doc! { "$set": { "seq": i64::from(seq) } },
                options,
            )
            .await?;
        Ok(())
    }

    /// Kept for future direct seeding; current migrations go through `import_document`.
    pub async fn collection_names(&self) -> Result<Vec<String>, DbError> {
        Ok(self
            .db
            .list_collection_names(None)
            .await
            .unwrap_or_default())
    }

    pub async fn list_backups(&self, server_id: u32) -> Result<Vec<BackupRow>, DbError> {
        let docs = self.find_all("backups", doc! { "server_id": i64::from(server_id) }).await?;
        let mut rows = Vec::new();
        for doc in docs {
            if doc.get("deleted_at").is_some() && !matches!(doc.get("deleted_at").unwrap(), Bson::Null) { continue; }
            rows.push(BackupRow {
                id: b_i64(doc.get("id").or_else(|| doc.get("_id"))),
                server_id: b_u32(doc.get("server_id")),
                uuid: b_string(doc.get("uuid")),
                upload_id: b_opt_string(doc.get("upload_id")),
                name: b_string(doc.get("name")),
                ignored_files: doc.get("ignored_files").map(|v| v.to_string()).unwrap_or_else(|| "[]".to_string()),
                disk: b_string(doc.get("disk")),
                checksum: b_opt_string(doc.get("checksum")),
                bytes: b_i64(doc.get("bytes")) as i64,
                is_successful: b_bool(doc.get("is_successful")),
                is_locked: b_bool(doc.get("is_locked")),
                completed_at: b_opt_string(doc.get("completed_at")),
                created_at: b_string(doc.get("created_at")),
                updated_at: b_string(doc.get("updated_at")),
                deleted_at: b_opt_string(doc.get("deleted_at")),
            });
        }
        rows.sort_by(|a,b| b.created_at.cmp(&a.created_at));
        Ok(rows)
    }

    pub async fn get_backup(&self, server_id: u32, backup_id: i64) -> Result<Option<BackupRow>, DbError> {
        let docs = self.find_all("backups", doc! { "server_id": i64::from(server_id), "id": backup_id }).await?;
        if docs.is_empty() { return Ok(None); }
        let doc = &docs[0];
        Ok(Some(BackupRow {
            id: b_i64(doc.get("id").or_else(|| doc.get("_id"))),
            server_id: b_u32(doc.get("server_id")),
            uuid: b_string(doc.get("uuid")),
            upload_id: b_opt_string(doc.get("upload_id")),
            name: b_string(doc.get("name")),
            ignored_files: doc.get("ignored_files").map(|v| v.to_string()).unwrap_or_else(|| "[]".to_string()),
            disk: b_string(doc.get("disk")),
            checksum: b_opt_string(doc.get("checksum")),
            bytes: b_i64(doc.get("bytes")) as i64,
            is_successful: b_bool(doc.get("is_successful")),
            is_locked: b_bool(doc.get("is_locked")),
            completed_at: b_opt_string(doc.get("completed_at")),
            created_at: b_string(doc.get("created_at")),
            updated_at: b_string(doc.get("updated_at")),
            deleted_at: b_opt_string(doc.get("deleted_at")),
        }))
    }

    pub async fn create_backup(&self, server_id: u32, uuid: &str, name: &str, ignored_files: &str, disk: &str, is_locked: bool) -> Result<BackupRow, DbError> {
        let id = self.next_id("backups").await?;
        let now = chrono::Utc::now().to_rfc3339();
        self.coll("backups").insert_one(doc! {
            "_id": i64::from(id), "id": i64::from(id), "server_id": i64::from(server_id), "uuid": uuid,
            "name": name, "ignored_files": ignored_files, "disk": disk, "is_locked": is_locked,
            "is_successful": false, "bytes": 0i64, "created_at": &now, "updated_at": &now,
        }, None).await?;
        self.get_backup(server_id, i64::from(id)).await.map(|o| o.unwrap())
    }

    pub async fn toggle_backup_lock(&self, backup_id: i64) -> Result<BackupRow, DbError> {
        // fetch current
        let docs = self.find_all("backups", doc! { "id": backup_id }).await?;
        if docs.is_empty() { return Err(DbError::Other("not found".to_string())); }
        let current = b_bool(docs[0].get("is_locked"));
        let now = chrono::Utc::now().to_rfc3339();
        self.coll("backups").update_one(doc! { "id": backup_id }, doc! { "$set": { "is_locked": !current, "updated_at": &now } }, None).await?;
        // return updated row (server_id needed)
        let server_id = b_u32(docs[0].get("server_id"));
        self.get_backup(server_id, backup_id).await.map(|o| o.unwrap())
    }

    pub async fn delete_backup(&self, backup_id: i64) -> Result<(), DbError> {
        let now = chrono::Utc::now().to_rfc3339();
        self.coll("backups").update_one(doc! { "id": backup_id }, doc! { "$set": { "deleted_at": &now } }, None).await?;
        Ok(())
    }

    pub async fn update_user_totp(&self, user_id: u32, totp_secret: Option<&str>, use_totp: bool) -> Result<(), DbError> {
        self.coll("users").update_one(doc! { "id": i64::from(user_id) }, doc! { "$set": { "totp_secret": totp_secret, "use_totp": use_totp, "totp_authenticated_at": null } }, None).await?;
        Ok(())
    }

    pub async fn list_ssh_keys(&self, user_id: u32) -> Result<Vec<SshKeyRow>, DbError> {
        let docs = self.find_all("user_ssh_keys", doc! { "user_id": i64::from(user_id) }).await?;
        let mut rows = Vec::new();
        for doc in docs {
            rows.push(SshKeyRow {
                id: b_u32(doc.get("id").or_else(|| doc.get("_id"))),
                user_id: b_u32(doc.get("user_id")),
                name: b_string(doc.get("name")),
                fingerprint: b_string(doc.get("fingerprint")),
                public_key: b_string(doc.get("public_key")),
                created_at: b_opt_string(doc.get("created_at")),
                updated_at: b_opt_string(doc.get("updated_at")),
            });
        }
        Ok(rows)
    }

    pub async fn create_ssh_key(&self, user_id: u32, name: &str, public_key: &str, fingerprint: &str) -> Result<SshKeyRow, DbError> {
        let id = self.next_id("user_ssh_keys").await?;
        let now = chrono::Utc::now().to_rfc3339();
        self.coll("user_ssh_keys").insert_one(doc! {
            "_id": i64::from(id), "id": i64::from(id), "user_id": i64::from(user_id),
            "name": name, "fingerprint": fingerprint, "public_key": public_key,
            "created_at": &now, "updated_at": &now,
        }, None).await?;
        let rows = self.list_ssh_keys(user_id).await?;
        rows.into_iter().find(|r| r.id == id as u32).ok_or_else(|| DbError::Other("not found".to_string()))
    }

    pub async fn delete_ssh_key(&self, user_id: u32, key_id: u32) -> Result<(), DbError> {
        let now = chrono::Utc::now().to_rfc3339();
        self.coll("user_ssh_keys").update_one(doc! { "id": i64::from(key_id), "user_id": i64::from(user_id) }, doc! { "$set": { "deleted_at": &now } }, None).await?;
        Ok(())
    }

    pub async fn list_activity(&self, _user_id: u32, _page: u32, _per_page: u32) -> Result<Vec<ActivityLogRow>, DbError> {
        Ok(Vec::new())
    }

    pub async fn replace_recovery_tokens(&self, user_id: u32, tokens: &[String]) -> Result<(), DbError> {
        self.coll("recovery_tokens").delete_many(doc! { "user_id": i64::from(user_id) }, None).await?;
        let now = chrono::Utc::now().to_rfc3339();
        for token in tokens {
            let id = self.next_id("recovery_tokens").await?;
            self.coll("recovery_tokens").insert_one(doc! { "_id": i64::from(id), "id": i64::from(id), "user_id": i64::from(user_id), "token": token, "created_at": &now }, None).await?;
        }
        Ok(())
    }
    pub async fn delete_recovery_tokens(&self, user_id: u32) -> Result<(), DbError> {
        self.coll("recovery_tokens").delete_many(doc! { "user_id": i64::from(user_id) }, None).await?;
        Ok(())
    }

    pub async fn list_servers_by_node(&self, node_id: u32) -> Result<Vec<ServerRow>, DbError> {
        let docs = self.find_all("servers", doc! { "node_id": i64::from(node_id) }).await?;
        let mut rows = Vec::new();
        for doc in docs {
            if let Some(row) = self.hydrate_server(Some(doc)).await? { rows.push(row); }
        }
        Ok(rows)
    }
    pub async fn reset_server_states(&self, node_id: u32) -> Result<(), DbError> {
        self.coll("servers").update_many(doc! { "node_id": i64::from(node_id), "status": { "$in": ["installing","restoring_backup"] } }, doc! { "$set": { "status": null } }, None).await?;
        Ok(())
    }
    // ---- Remote daemon helpers ----

    pub async fn get_backup_by_uuid(&self, uuid: &str) -> Result<Option<BackupRow>, DbError> {
        let found = self.coll("backups").find_one(doc! { "uuid": uuid }, None).await?;
        Ok(found.as_ref().map(|d| BackupRow {
            id: b_i64(d.get("id").or_else(|| d.get("_id"))) as i64,
            server_id: b_u32(d.get("server_id")),
            uuid: b_string(d.get("uuid")),
            upload_id: b_opt_string(d.get("upload_id")),
            name: b_string(d.get("name")),
            ignored_files: b_string(d.get("ignored_files")),
            disk: b_string(d.get("disk")),
            checksum: b_opt_string(d.get("checksum")),
            bytes: b_i64(d.get("bytes")),
            is_successful: b_bool(d.get("is_successful")),
            is_locked: b_bool(d.get("is_locked")),
            completed_at: b_opt_string(d.get("completed_at")),
            created_at: b_string(d.get("created_at")),
            updated_at: b_string(d.get("updated_at")),
            deleted_at: b_opt_string(d.get("deleted_at")),
        }))
    }

    pub async fn update_backup_status(&self, backup_id: i64, is_successful: bool, checksum: Option<String>, bytes: i64, completed_at: chrono::DateTime<chrono::Utc>, is_locked: bool) -> Result<(), DbError> {
        self.coll("backups").update_one(
            doc! { "id": backup_id },
            doc! { "$set": {
                "is_successful": is_successful,
                "checksum": checksum.map(Bson::String).unwrap_or(Bson::Null),
                "bytes": bytes,
                "completed_at": completed_at.to_rfc3339(),
                "is_locked": is_locked,
                "updated_at": chrono::Utc::now().to_rfc3339(),
            }},
            None,
        ).await?;
        Ok(())
    }

    pub async fn get_active_transfer(&self, server_id: u32) -> Result<Option<ServerTransferRow>, DbError> {
        let docs = self.find_all("server_transfers", doc! { "server_id": i64::from(server_id) }).await?;
        // simpler: pick last with successful null
        let mut best: Option<ServerTransferRow> = None;
        for d in &docs {
            let succ = d.get("successful");
            let is_null = succ.is_none() || matches!(succ, Some(Bson::Null));
            if !is_null { continue; }
            let row = ServerTransferRow {
                id: b_u32(d.get("id").or_else(|| d.get("_id"))),
                server_id: b_u32(d.get("server_id")),
                successful: None,
                old_node: b_u32(d.get("old_node")),
                new_node: b_u32(d.get("new_node")),
                old_allocation: b_u32(d.get("old_allocation")),
                new_allocation: b_u32(d.get("new_allocation")),
                old_additional_allocations: b_opt_string(d.get("old_additional_allocations")),
                new_additional_allocations: b_opt_string(d.get("new_additional_allocations")),
            };
            if best.as_ref().map(|b| row.id > b.id).unwrap_or(true) { best = Some(row); }
        }
        Ok(best)
    }

    pub async fn save_transfer(&self, transfer: &ServerTransferRow) -> Result<(), DbError> {
        self.coll("server_transfers").update_one(
            doc! { "id": i64::from(transfer.id) },
            doc! { "$set": { "successful": transfer.successful.map(Bson::Boolean).unwrap_or(Bson::Null), "updated_at": chrono::Utc::now().to_rfc3339() } },
            None,
        ).await?;
        Ok(())
    }

    pub async fn unassign_allocations(&self, ids: &[u32]) -> Result<(), DbError> {
        if ids.is_empty() { return Ok(()); }
        let ids: Vec<i64> = ids.iter().map(|i| i64::from(*i)).collect();
        self.coll("allocations").update_many(doc! { "id": { "$in": ids } }, doc! { "$set": { "server_id": Bson::Null } }, None).await?;
        Ok(())
    }

    pub async fn create_activity_log(&self, event: &str, ip: &str, properties: &str, timestamp: chrono::DateTime<chrono::Utc>, actor_id: Option<u32>, actor_type: Option<&str>) -> Result<i64, DbError> {
        let id = self.next_id("activity_logs").await? as i64;
        let doc = doc! {
            "_id": id,
            "id": id,
            "batch": Bson::Null,
            "event": event,
            "ip": ip,
            "description": Bson::Null,
            "actor_type": actor_type.map(|s: &str| Bson::String(s.to_string())).unwrap_or(Bson::Null),
            "actor_id": actor_id.map(|v| i64::from(v)).map(Bson::Int64).unwrap_or(Bson::Null),
            "api_key_id": Bson::Null,
            "properties": properties,
            "timestamp": timestamp.to_rfc3339(),
        };
        self.coll("activity_logs").insert_one(doc, None).await?;
        Ok(id)
    }

    pub async fn create_activity_subject(&self, activity_log_id: i64, subject_type: &str, subject_id: i64) -> Result<(), DbError> {
        let id = self.next_id("activity_log_subjects").await? as i64;
        self.coll("activity_log_subjects").insert_one(doc! {
            "_id": id,
            "id": id,
            "activity_log_id": activity_log_id,
            "subject_type": subject_type,
            "subject_id": subject_id,
        }, None).await?;
        Ok(())
    }

    pub async fn list_backups_for_servers(&self, server_ids: &[u32]) -> Result<Vec<BackupRow>, DbError> {
        if server_ids.is_empty() { return Ok(Vec::new()); }
        let ids: Vec<i64> = server_ids.iter().map(|i| i64::from(*i)).collect();
        let docs = self.find_all("backups", doc! { "server_id": { "$in": ids } }).await?;
        Ok(docs.iter().map(|d| BackupRow {
            id: b_i64(d.get("id").or_else(|| d.get("_id"))) as i64,
            server_id: b_u32(d.get("server_id")),
            uuid: b_string(d.get("uuid")),
            upload_id: b_opt_string(d.get("upload_id")),
            name: b_string(d.get("name")),
            ignored_files: b_string(d.get("ignored_files")),
            disk: b_string(d.get("disk")),
            checksum: b_opt_string(d.get("checksum")),
            bytes: b_i64(d.get("bytes")),
            is_successful: b_bool(d.get("is_successful")),
            is_locked: b_bool(d.get("is_locked")),
            completed_at: b_opt_string(d.get("completed_at")),
            created_at: b_string(d.get("created_at")),
            updated_at: b_string(d.get("updated_at")),
            deleted_at: b_opt_string(d.get("deleted_at")),
        }).collect())
    }

}
