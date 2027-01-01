use crate::config::{CacheLayer, Config};
use crate::state::AppState;
use axum::body::{to_bytes, Body, Bytes};
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use parking_lot::RwLock;
use redis::AsyncCommands;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SHARDS: usize = 64;
const MAX_CACHED_BODY: usize = 1024 * 1024;
const REDIS_VERSION_KEY: &str = "rust-api:cache-version";
const REDIS_PREFIX: &str = "rust-api";

struct Entry {
    expires_at: Instant,
    value: String,
}

struct RamStore {
    shards: Vec<RwLock<HashMap<String, Entry>>>,
    hits: AtomicU64,
    misses: AtomicU64,
}

impl RamStore {
    fn new() -> Self {
        Self {
            shards: (0..SHARDS).map(|_| RwLock::new(HashMap::new())).collect(),
            hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
        }
    }

    fn shard(&self, key: &str) -> &RwLock<HashMap<String, Entry>> {
        let mut hasher = DefaultHasher::new();
        key.hash(&mut hasher);
        &self.shards[(hasher.finish() as usize) % SHARDS]
    }

    fn get(&self, key: &str) -> Option<String> {
        let mut guard = self.shard(key).write();
        let expired = match guard.get(key) {
            Some(entry) => {
                if entry.expires_at <= Instant::now() {
                    true
                } else {
                    self.hits.fetch_add(1, Ordering::Relaxed);
                    return Some(entry.value.clone());
                }
            }
            None => false,
        };
        if expired {
            guard.remove(key);
        }
        self.misses.fetch_add(1, Ordering::Relaxed);
        None
    }

    fn set(&self, key: String, value: String, ttl: Duration) {
        let entry = Entry {
            expires_at: Instant::now() + ttl,
            value,
        };
        self.shard(&key).write().insert(key, entry);
    }

    fn clear(&self) {
        for shard in &self.shards {
            shard.write().clear();
        }
    }
}

struct RedisStore {
    manager: redis::aio::ConnectionManager,
    version: AtomicU64,
}

impl RedisStore {
    fn full_key(&self, key: &str) -> String {
        format!(
            "{REDIS_PREFIX}:v{}:{key}",
            self.version.load(Ordering::Relaxed)
        )
    }
}

#[derive(Clone)]
enum CacheInner {
    None,
    Ram(Arc<RamStore>),
    Redis(Arc<RedisStore>),
}

/// Cache facade: `none`, in-process `ram`, or `redis` (`REDIS_URL`).
#[derive(Clone)]
pub struct Cache {
    inner: CacheInner,
    ttl_seconds: u64,
}

impl Cache {
    pub async fn connect(config: &Config) -> Result<Self, String> {
        let inner = match config.cache_layer {
            CacheLayer::None => CacheInner::None,
            CacheLayer::Ram => CacheInner::Ram(Arc::new(RamStore::new())),
            CacheLayer::Redis => {
                let url = config
                    .redis_url
                    .as_deref()
                    .ok_or_else(|| "REDIS_URL is required when CACHE_LAYER=redis".to_string())?;
                let client = redis::Client::open(url)
                    .map_err(|error| format!("invalid REDIS_URL: {error}"))?;
                let mut manager = redis::aio::ConnectionManager::new(client)
                    .await
                    .map_err(|error| format!("failed to connect to Redis at REDIS_URL: {error}"))?;
                let version: Option<u64> = redis::cmd("GET")
                    .arg(REDIS_VERSION_KEY)
                    .query_async(&mut manager)
                    .await
                    .unwrap_or(None);
                CacheInner::Redis(Arc::new(RedisStore {
                    manager,
                    version: AtomicU64::new(version.unwrap_or(0)),
                }))
            }
        };
        Ok(Self {
            inner,
            ttl_seconds: config.cache_ttl_seconds,
        })
    }

    pub fn layer_name(&self) -> &'static str {
        match self.inner {
            CacheInner::None => "none",
            CacheInner::Ram(_) => "ram",
            CacheInner::Redis(_) => "redis",
        }
    }

    pub fn enabled(&self) -> bool {
        self.ttl_seconds > 0 && !matches!(self.inner, CacheInner::None)
    }

    pub fn ttl(&self) -> Duration {
        Duration::from_secs(self.ttl_seconds)
    }

    pub async fn get_json<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        if !self.enabled() {
            return None;
        }
        let raw = match &self.inner {
            CacheInner::None => None,
            CacheInner::Ram(store) => store.get(key),
            CacheInner::Redis(store) => {
                let mut conn = store.manager.clone();
                let full = store.full_key(key);
                match conn.get::<_, Option<String>>(&full).await {
                    Ok(value) => value,
                    Err(error) => {
                        tracing::warn!(%error, "redis cache get failed");
                        None
                    }
                }
            }
        }?;
        serde_json::from_str(&raw).ok()
    }

    pub async fn set_json<T: Serialize>(&self, key: &str, value: &T) {
        if !self.enabled() {
            return;
        }
        let Ok(raw) = serde_json::to_string(value) else {
            return;
        };
        match &self.inner {
            CacheInner::None => {}
            CacheInner::Ram(store) => store.set(key.to_string(), raw, self.ttl()),
            CacheInner::Redis(store) => {
                let mut conn = store.manager.clone();
                let full = store.full_key(key);
                let ttl = self.ttl_seconds;
                if let Err(error) = conn
                    .set_ex::<_, _, ()>(&full, raw, ttl)
                    .await
                {
                    tracing::warn!(%error, "redis cache set failed");
                }
            }
        }
    }

    /// Drop every cached entry owned by the Rust API.
    /// RAM: clears all shards. Redis: bumps a version key, old keys expire by TTL.
    pub async fn clear(&self) {
        match &self.inner {
            CacheInner::None => {}
            CacheInner::Ram(store) => store.clear(),
            CacheInner::Redis(store) => {
                let mut conn = store.manager.clone();
                let incremented: Result<i64, redis::RedisError> = redis::cmd("INCR")
                    .arg(REDIS_VERSION_KEY)
                    .query_async(&mut conn)
                    .await;
                match incremented {
                    Ok(version) => {
                        store.version.store(version.max(0) as u64, Ordering::Relaxed);
                    }
                    Err(error) => {
                        tracing::warn!(%error, "redis cache clear failed");
                        store.version.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct CachedResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

/// Cache safe GET responses under `/api/*` in the configured cache layer.
/// Any successful write clears the cache.
pub async fn response_cache_middleware(
    State(state): State<AppState>,
    request: Request<Body>,
    next: Next,
) -> Response {
    if !state.cache.enabled() {
        return next.run(request).await;
    }

    let method = request.method().clone();
    let path = request.uri().path().to_string();
    let is_api = path.starts_with("/api/");
    let is_mutation = method != Method::GET
        && method != Method::HEAD
        && (is_api || path.starts_with("/auth/"));

    if method == Method::GET && is_api {
        if let Some(auth) = request
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
        {
            let query = request.uri().query().unwrap_or("");
            let key = format!("http:{path}?{query}|{auth}");
            if let Some(cached) = state.cache.get_json::<CachedResponse>(&key).await {
                let mut headers = HeaderMap::new();
                for (name, value) in &cached.headers {
                    if let (Ok(name), Ok(value)) = (
                        HeaderName::from_bytes(name.as_bytes()),
                        HeaderValue::from_str(value),
                    ) {
                        headers.append(name, value);
                    }
                }
                let mut response = Response::builder()
                    .status(StatusCode::from_u16(cached.status).unwrap_or(StatusCode::OK))
                    .body(Body::from(Bytes::from(cached.body)))
                    .expect("valid cached response");
                *response.headers_mut() = headers;
                return response;
            }

            let response = next.run(request).await;
            let (parts, body) = response.into_parts();
            let Ok(bytes) = to_bytes(body, MAX_CACHED_BODY).await else {
                return Response::from_parts(parts, Body::empty());
            };
            let is_json = parts
                .headers
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .map(|value| value.starts_with("application/json"))
                .unwrap_or(false);
            if parts.status == StatusCode::OK && is_json {
                let headers = parts
                    .headers
                    .iter()
                    .filter_map(|(name, value)| {
                        value
                            .to_str()
                            .ok()
                            .map(|value| (name.as_str().to_string(), value.to_string()))
                    })
                    .collect();
                let cached = CachedResponse {
                    status: parts.status.as_u16(),
                    headers,
                    body: bytes.to_vec(),
                };
                state.cache.set_json(&key, &cached).await;
            }
            return Response::from_parts(parts, Body::from(bytes));
        }
    }

    let response = next.run(request).await;
    if is_mutation && response.status().is_success() {
        state.cache.clear().await;
    }
    response
}
