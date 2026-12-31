use crate::db::repo::ServerRepository;
use crate::error::{AppError, AppResult};
use crate::models::{NewServer, Server};
use bson::doc;
use mongodb::Client;
use uuid::Uuid;

/// MongoDB-backed server repository.
pub struct MongoServerRepository {
    client: Client,
    db_name: String,
}

impl MongoServerRepository {
    pub fn new(client: Client, db_name: impl Into<String>) -> Self {
        Self {
            client,
            db_name: db_name.into(),
        }
    }

    fn collection(&self) -> mongodb::Collection<bson::Document> {
        self.client
            .database(&self.db_name)
            .collection::<bson::Document>("servers")
    }
}

#[async_trait::async_trait]
impl ServerRepository for MongoServerRepository {
    async fn find_by_id(&self, id: &str) -> AppResult<Option<Server>> {
        let id: i64 = id
            .parse()
            .map_err(|_| AppError::Validation("invalid server id".into()))?;
        self.find_one(doc! { "id": id }).await
    }

    async fn find_by_uuid(&self, uuid: &str) -> AppResult<Option<Server>> {
        self.find_one(doc! { "uuid": uuid }).await
    }

    async fn find_by_owner(&self, owner_id: &str) -> AppResult<Vec<Server>> {
        let owner_id: i64 = owner_id
            .parse()
            .map_err(|_| AppError::Validation("invalid owner id".into()))?;
        let mut cursor = self
            .collection()
            .find(doc! { "owner_id": owner_id }, None)
            .await
            .map_err(|e| AppError::MongoDb(e.to_string()))?;
        let mut out = Vec::new();
        while cursor
            .advance()
            .await
            .map_err(|e| AppError::MongoDb(e.to_string()))?
        {
            out.push(document_to_server(
                cursor
                    .deserialize_current()
                    .map_err(|e| AppError::MongoDb(e.to_string()))?,
            ));
        }
        Ok(out)
    }

    async fn create(&self, input: &NewServer) -> AppResult<Server> {
        let uuid = Uuid::new_v4().to_string();
        let uuid_short = uuid[..8].to_string();
        let doc = doc! {
            "uuid": &uuid,
            "uuid_short": &uuid_short,
            "owner_id": input.owner_id,
            "allocation_id": input.allocation_id,
            "egg_id": input.egg_id,
            "name": &input.name,
            "description": input.description.as_deref(),
            "status": "installing",
            "memory": input.memory,
            "swap": input.swap,
            "disk": input.disk,
            "io": input.io,
            "cpu": input.cpu,
            "threads": input.threads.as_deref(),
            "oom_disabled": input.oom_disabled.unwrap_or(true),
            "skip_scripts": input.skip_scripts.unwrap_or(false),
            "startup": &input.startup,
            "image": &input.image,
            "database_limit": input.database_limit.unwrap_or(0),
            "allocation_limit": input.allocation_limit.unwrap_or(0),
            "backup_limit": input.backup_limit.unwrap_or(0),
            "is_suspended": false,
        };
        self.collection()
            .insert_one(doc, None)
            .await
            .map_err(|e| AppError::MongoDb(e.to_string()))?;
        self.find_by_uuid(&uuid)
            .await?
            .ok_or_else(|| AppError::MongoDb("server create failed to return document".into()))
    }

    async fn update_status(&self, id: &str, status: &str) -> AppResult<()> {
        let id: i64 = id
            .parse()
            .map_err(|_| AppError::Validation("invalid server id".into()))?;
        let filter = doc! { "id": id };
        let update = doc! { "$set": { "status": status } };
        self.collection()
            .update_one(filter, update, None)
            .await
            .map_err(|e| AppError::MongoDb(e.to_string()))?;
        Ok(())
    }

    async fn delete(&self, id: &str) -> AppResult<()> {
        let id: i64 = id
            .parse()
            .map_err(|_| AppError::Validation("invalid server id".into()))?;
        self.collection()
            .delete_one(doc! { "id": id }, None)
            .await
            .map_err(|e| AppError::MongoDb(e.to_string()))?;
        Ok(())
    }
}

impl MongoServerRepository {
    async fn find_one(&self, filter: bson::Document) -> AppResult<Option<Server>> {
        let doc = self
            .collection()
            .find_one(filter, None)
            .await
            .map_err(|e| AppError::MongoDb(e.to_string()))?;
        Ok(doc.map(document_to_server))
    }
}

fn document_to_server(doc: &bson::Document) -> Server {
    let get_str = |doc: &bson::Document, k: &str| doc.get_str(k).unwrap_or("").to_string();
    let get_opt_str =
        |doc: &bson::Document, k: &str| doc.get(k).and_then(|v| v.as_str()).map(|s| s.to_string());
    let get_i64 = |doc: &bson::Document, k: &str| doc.get_i64(k).unwrap_or(0);
    let get_bool = |doc: &bson::Document, k: &str| doc.get_bool(k).unwrap_or(false);
    let uuid = Uuid::parse_str(&get_str(doc, "uuid")).unwrap_or(Uuid::nil());
    Server {
        id: get_i64(doc, "id"),
        uuid,
        uuid_short: get_str(doc, "uuid_short"),
        external_id: get_opt_str(doc, "external_id"),
        owner_id: get_i64(doc, "owner_id"),
        node_id: doc.get("node_id").and_then(|v| v.as_i64()),
        allocation_id: doc.get("allocation_id").and_then(|v| v.as_i64()),
        egg_id: doc.get("egg_id").and_then(|v| v.as_i64()),
        name: get_str(doc, "name"),
        description: get_opt_str(doc, "description"),
        status: get_str(doc, "status"),
        memory: get_i64(doc, "memory"),
        swap: get_i64(doc, "swap"),
        disk: get_i64(doc, "disk"),
        io: get_i64(doc, "io"),
        cpu: get_i64(doc, "cpu"),
        threads: get_opt_str(doc, "threads"),
        oom_disabled: get_bool(doc, "oom_disabled"),
        skip_scripts: get_bool(doc, "skip_scripts"),
        startup: get_str(doc, "startup"),
        image: get_str(doc, "image"),
        database_limit: get_i64(doc, "database_limit"),
        allocation_limit: get_i64(doc, "allocation_limit"),
        backup_limit: get_i64(doc, "backup_limit"),
        is_suspended: get_bool(doc, "is_suspended"),
        created_at: get_opt_str(doc, "created_at"),
        updated_at: get_opt_str(doc, "updated_at"),
    }
}
