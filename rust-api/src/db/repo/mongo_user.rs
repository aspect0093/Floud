use crate::db::repo::UserRepository;
use crate::error::{AppError, AppResult};
use crate::models::{NewUser, User};
use bson::doc;
use mongodb::Client;
use uuid::Uuid;

/// MongoDB-backed user repository.
pub struct MongoUserRepository {
    client: Client,
    db_name: String,
}

impl MongoUserRepository {
    pub fn new(client: Client, db_name: impl Into<String>) -> Self {
        Self {
            client,
            db_name: db_name.into(),
        }
    }

    fn collection(&self) -> mongodb::Collection<bson::Document> {
        self.client
            .database(&self.db_name)
            .collection::<bson::Document>("users")
    }
}

#[async_trait::async_trait]
impl UserRepository for MongoUserRepository {
    async fn find_by_id(&self, id: &str) -> AppResult<Option<User>> {
        let id: i64 = id
            .parse()
            .map_err(|_| AppError::Validation("invalid user id".into()))?;
        let filter = doc! { "id": id };
        self.find_one(filter).await
    }

    async fn find_by_uuid(&self, uuid: &str) -> AppResult<Option<User>> {
        let filter = doc! { "uuid": uuid };
        self.find_one(filter).await
    }

    async fn find_by_email(&self, email: &str) -> AppResult<Option<User>> {
        let filter = doc! { "email": email };
        self.find_one(filter).await
    }

    async fn create(&self, input: &NewUser) -> AppResult<User> {
        let uuid = Uuid::new_v4().to_string();
        let doc = doc! {
            "uuid": &uuid,
            "username": &input.username,
            "email": &input.email,
            "name_first": input.name_first.as_deref(),
            "name_last": input.name_last.as_deref(),
            "password": &input.password,
            "language": input.language.as_deref().unwrap_or("en"),
            "use_totp": false,
            "root_admin": input.root_admin.unwrap_or(false),
        };
        self.collection()
            .insert_one(doc, None)
            .await
            .map_err(|e| AppError::MongoDb(e.to_string()))?;
        self.find_by_uuid(&uuid)
            .await?
            .ok_or_else(|| AppError::MongoDb("user create failed to return document".into()))
    }

    async fn update_password(&self, id: &str, hash: &str) -> AppResult<()> {
        let id: i64 = id
            .parse()
            .map_err(|_| AppError::Validation("invalid user id".into()))?;
        let filter = doc! { "id": id };
        let update = doc! { "$set": { "password": hash } };
        self.collection()
            .update_one(filter, update, None)
            .await
            .map_err(|e| AppError::MongoDb(e.to_string()))?;
        Ok(())
    }

    async fn set_totp(&self, _id: &str, _secret: Option<&str>, _enabled: bool) -> AppResult<()> {
        Ok(())
    }

    async fn increment_login(&self, _id: &str) -> AppResult<()> {
        Ok(())
    }
}

impl MongoUserRepository {
    async fn find_one(&self, filter: bson::Document) -> AppResult<Option<User>> {
        let doc = self
            .collection()
            .find_one(filter, None)
            .await
            .map_err(|e| AppError::MongoDb(e.to_string()))?;
        Ok(doc.map(document_to_user))
    }
}

fn document_to_user(doc: &bson::Document) -> User {
    let get_str = |doc: &bson::Document, k: &str| doc.get_str(k).unwrap_or("").to_string();
    let get_opt_str =
        |doc: &bson::Document, k: &str| doc.get(k).and_then(|v| v.as_str()).map(|s| s.to_string());
    let get_i64 = |doc: &bson::Document, k: &str| doc.get_i64(k).unwrap_or(0);
    let get_bool = |doc: &bson::Document, k: &str| doc.get_bool(k).unwrap_or(false);
    let uuid = Uuid::parse_str(&get_str(doc, "uuid")).unwrap_or(Uuid::nil());
    User {
        id: get_i64(doc, "id"),
        uuid,
        external_id: get_opt_str(doc, "external_id"),
        username: get_str(doc, "username"),
        email: get_str(doc, "email"),
        name_first: get_opt_str(doc, "name_first"),
        name_last: get_opt_str(doc, "name_last"),
        password: get_opt_str(doc, "password"),
        language: get_str(doc, "language"),
        use_totp: get_bool(doc, "use_totp"),
        root_admin: get_bool(doc, "root_admin"),
        created_at: get_opt_str(doc, "created_at"),
        updated_at: get_opt_str(doc, "updated_at"),
    }
}
