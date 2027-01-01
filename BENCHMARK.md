# API benchmark: Laravel panel vs Rust backend

Date: 2026-12-31 (updated after adding the MongoDB backend and the RAM cache)
Environment: 2 vCPU, 4 GB RAM, MySQL 8.0.44, MongoDB 8.0.4 (local, no auth), Node.js 24 load generator.
Laravel: PHP 8.4.23 (static build, opcache on, 4 server workers, production mode with config/route/view/event caches on, rate limits raised to 1,000,000/min for the test only).
Rust: `rust-api/` release build (`opt-level = 3`, thin LTO, `panic = "abort"`), single process, `CACHE_LAYER=ram` (`CACHE_TTL_SECONDS=30`), no rate limiter. Redis 7.2.5 was also tested locally for `CACHE_LAYER=redis`.
All runs used the same data and the same API keys.

## Test candidates

| Candidate | What it is | Runnable? |
|---|---|---|
| Panel API (PHP/Laravel) | Full app in `app/` and `routes/`: 263 API routes + 9 auth/web routes | Yes |
| `rust-api/` + MySQL | Axum + sqlx: 38 `/api/*` routes (client + application core, incl. account API keys, eggs, tags, schedules, subusers, allocations), 4 opaque-token auth helpers, `/health`; RAM cache | Yes, **0 errors, 0 warnings** |
| `rust-api/` + MongoDB | Same binary with `DATABASE_DRIVER=mongo` and a `mongodb://` `DATABASE_URL`; data copied from MySQL with `migrate-mongo`; RAM cache | Yes, **0 errors, 0 warnings** |
| `rust-backend/` | 11-line CLI that prints one snowflake ID | Yes, but it is not an API server |

`rust-api` is **not** a full port of the panel. It covers the core client and application API endpoints listed below and returns the same JSON as Laravel for them; the rest of the 263 routes exist only in Laravel.

## Results (same endpoints, same keys, same data)

Load generator: `scripts/benchmark-api.mjs` (HTTP keep-alive, Node `http` agent).
- Latency: 200 sequential requests after 20 warmup requests.
- Throughput: 16 concurrent connections for 8 seconds after warmup.
- All responses 200 OK, 0% errors on every stack.

| Endpoint | Laravel p50 (1 client) | Rust SQL+cache p50 | Rust Mongo+cache p50 | Laravel RPS (16 clients) | Rust SQL+cache RPS | Rust Mongo+cache RPS |
|---|---:|---:|---:|---:|---:|---:|
| `GET /api/client/account` | 39.93 ms | 4.50 ms | 3.30 ms | 40.33 | 3128 | 3783 |
| `GET /api/client` | 86.08 ms | 3.49 ms | 2.23 ms | 20.98 | 3797 | 5224 |
| `GET /api/client/permissions` | 39.26 ms | 3.00 ms | 2.85 ms | 38.97 | 4224 | 4440 |
| `GET /api/application/users` | 49.52 ms | 2.83 ms | 3.13 ms | 37.50 | 4324 | 4017 |
| `GET /api/application/users/1` | 47.58 ms | 2.82 ms | 3.81 ms | 36.33 | 4550 | 3683 |
| `GET /api/client/servers/{uuid}` | 80.94 ms | 3.39 ms | 2.50 ms | 23.26 | 4006 | 4679 |
| `GET /api/application/servers/1` | 67.95 ms | 2.73 ms | 3.71 ms | 26.57 | 4500 | 3594 |

The p50 latency with one client is dominated by the Node load generator's own per-request overhead (about 2-4 ms); throughput is the better measure of server speed here.

### RAM cache effect (same Rust binary, MySQL backend)

| Endpoint | No cache RPS (16 clients) | RAM cache RPS (16 clients) | Gain |
|---|---:|---:|---:|
| `GET /api/client/account` | 838 | 3128 | 3.7x |
| `GET /api/client` | 266 | 3797 | 14.3x |
| `GET /api/client/permissions` | 884 | 4224 | 4.8x |
| `GET /api/application/users` | 474 | 4324 | 9.1x |
| `GET /api/application/users/1` | 572 | 4550 | 8.0x |
| `GET /api/client/servers/{uuid}` | 263 | 4006 | 15.2x |
| `GET /api/application/servers/1` | 331 | 4500 | 13.6x |

### Redis cache layer (SQL backend, `CACHE_LAYER=redis`, local Redis)

| Endpoint | Redis cache RPS (16 clients) | Redis cache p50 |
|---|---:|---:|
| `GET /api/client/account` | 1490 | 8.47 ms |
| `GET /api/client` | 1392 | 9.50 ms |
| `GET /api/client/permissions` | 1385 | 10.12 ms |
| `GET /api/application/users` | 1516 | 9.00 ms |
| `GET /api/application/users/1` | 1996 | 7.21 ms |
| `GET /api/client/servers/{uuid}` | 1938 | 7.25 ms |
| `GET /api/application/servers/1` | 2611 | 5.35 ms |

Summary on this VM, for these read endpoints:

- Rust + RAM cache is about **90x-250x** the Laravel throughput and **8x-39x** lower p50 latency (Laravel 21-40 RPS, 39-86 ms; Rust 3,100-5,200 RPS, 2.2-4.5 ms).
- Rust + Redis cache is about **50x-100x** the Laravel throughput (1,385-2,611 RPS, 5-10 ms p50).
- Rust without the cache is already faster than Laravel (264-884 RPS).
- MySQL and MongoDB both serve the same cached responses at the same speed. Uncached database work differs by backend; the cache hides it on repeated reads.
- RAM cache is faster than Redis here because it has no network round trip. Redis is the option when the cache must be shared or survive restarts.
- Response bodies are identical to Laravel (deep JSON compare); they are 4-5 bytes smaller only because Laravel escapes `/` as `\/`.

## Parity results

Verified against the live Laravel panel on the same data by deep-comparing parsed JSON responses:

All five modes tested (`sql+ram`, `sql+redis`, `sql+none`, `mongo+ram`, `mongo+redis`) returned 9/9 identical responses.

| Check | MySQL backend | MongoDB backend |
|---|---|---|
| `GET /api/client` (owner) | Identical | Identical |
| `GET /api/client/servers/{uuid}` (owner) | Identical | Identical |
| `GET /api/client` (subuser, limited permissions) | Identical | Identical |
| `GET /api/client/servers/{uuid}` (subuser: hidden startup, null allocation notes, `null_resource` variables, permissions meta) | Identical | Identical |
| `GET /api/client/permissions` | Identical | Identical |
| `GET /api/application/users?per_page=50` | Identical | Identical |
| `GET /api/application/servers` | Identical | Identical |
| `GET /api/application/servers/1` | Identical | Identical |
| `GET /api/application/locations` | Identical | Identical |
| `GET /api/application/nodes` | Identical | Identical |

Behavior checks:
- Auth: Laravel-compatible API keys with `floudc_`/`flouda_` prefixes for new client/application keys and legacy `ptlc_`/`ptla_` keys still accepted (lookup `api_keys.identifier`, AES-256-CBC + HMAC decrypt with `APP_KEY`, MAC check, constant-time compare, expiry, allowed IPs, ACL `r_*` columns, root-admin rule). Prefix family must match `key_type`. Opaque `floud_` user tokens (256-bit, hashed at rest) replace JWT for `/auth/*`.
- Error envelope and messages match Laravel for the tested 401/403/404/422 cases.
- Write endpoints tested on MySQL and MongoDB: create user (201), patch user (200), delete user (204), create/update/delete location, account API key create/list/delete with `floudc_` prefix, opaque `floud_` login / wrong password / `/auth/me` / `/auth/logout`. Cache is cleared on every successful write; verified that a list read immediately after create/patch/delete shows the new state.
- `POST /api/client/servers/{server}/power` and `/command` proxy to Wings over HTTPS with the decrypted node token, like Laravel. Not tested end-to-end because no Wings daemon runs in this sandbox.

Known deviations and limits:
- Validation error `meta` is `{}`; Laravel's production envelope also includes `meta.source_field` and `meta.rule`.
- Validation `meta.resource` uses `APP_URL` instead of the incoming request host.
- Cache TTL is 30 seconds. Writes made through the Rust API clear the cache at once; changes made directly in the database (or through the Laravel panel while Rust runs) can be stale for up to 30 seconds.
- The RAM cache is per process. Two Rust processes do not share it. The Redis cache is shared, uses keys under `rust-api:*`, and clear bumps a `rust-api:cache-version` key (old entries expire by TTL; other apps' Redis keys are not touched). Set `CACHE_LAYER=none` or `CACHE_TTL_SECONDS=0` to turn caching off.
- MongoDB reads load users/servers collections and filter in Rust. That is simple and correct but not indexed at the database level; the RAM cache covers repeated reads. SQL filters and paginates in the database.
- No rate limiting on the Rust API yet.
- No extension endpoints, admin API, remote API, or Wings endpoints.

## Coverage: what was ported and what was not

Laravel has 983 PHP files (~57k lines) and 278 route entries (263 API routes: admin 133, client 76, application 42, daemon 12). `rust-api` implements 38 `/api/*` routes plus 4 opaque-token auth helpers and `/health`. The full gap is listed in `rust-api/COVERAGE.md`:

| Area | Rust routes |
|---|---|
| Client | `GET /api/client`, `GET /api/client/permissions`, `GET /api/client/account`, `GET /api/client/servers/{server}`, `POST .../power`, `POST .../command` |
| Application users | `GET/POST /api/application/users`, `GET/PATCH/DELETE /api/application/users/{user}` |
| Application servers | `GET /api/application/servers`, `GET/DELETE /api/application/servers/{server}`, `DELETE .../force` |
| Application locations | `GET/POST /api/application/locations`, `GET/PATCH/PUT/DELETE /api/application/locations/{location}` |
| Application nodes | `GET /api/application/nodes`, `GET /api/application/nodes/{node}` |
| Auth helpers | `POST /auth/login`, `POST /auth/register`, `GET /auth/me`, `POST /auth/logout` (opaque `floud_` tokens) |
| Client API | adds `GET/POST /api/client/account/api-keys`, `DELETE /api/client/account/api-keys/{identifier}` (`floudc_` keys) |

Not ported (Laravel only): panel web UI, admin API, remote API, Wings/daemon endpoints, server creation/update/suspend/reinstall/transfer, files, databases, schedules, backups, subuser management, nests/eggs/database hosts CRUD, mounts, allocations management, activity logs, Sanctum/2FA/session auth, extension system, queue jobs, console commands, tests.

## Storage and cache design

Environment settings (see `rust-api/.env.example`):

| Variable | Values | Notes |
|---|---|---|
| `DATABASE_DRIVER` | `sql` or `mongo` | Main database. Default `sql` if missing. Invalid value stops startup. |
| `DATABASE_URL` | `mysql://user:pass@host:3306/db` or `mongodb://host:27017/db` | **Required.** The server does not start without it. The URL scheme must match the driver; a MongoDB URL must include the database name. |
| `CACHE_LAYER` | `none`, `ram`, `redis` | Default `ram`. Invalid value stops startup. |
| `REDIS_URL` | `redis://[:pass@]host:6379[/db]` | **Required only when `CACHE_LAYER=redis`.** Ignored for other cache layers. Startup fails if Redis is unreachable. |
| `PORT` | number | Default `8000`. |
| `CACHE_TTL_SECONDS` | number | Default `30`; `0` turns caching off. |
| `APP_KEY`, `APP_URL`, `HOST`, `TOKEN_TTL_SECONDS`, `BCRYPT_ROUNDS`, `DB_POOL_SIZE`, ... | | Same meaning as before; `TOKEN_TTL_SECONDS` defaults to 30 days. |

- **MongoDB data:** collections mirror the panel tables (`users`, `api_keys`, `servers`, `nodes`, `locations`, `allocations`, `eggs`, `egg_variables`, `server_variables`, `tags`, `taggables`, `subusers`, `counters`). Each document keeps the SQL column names and `_id = id`. `migrate-mongo <mysql-url> <mongodb-url>` (or `cargo run --release --bin migrate-mongo -- <mysql-url> <mongodb-url>`) copies all of them from MySQL.
- **Cache layers:** `none` = no caching; `ram` = 64-shard in-process map with TTL; `redis` = shared Redis with TTL. All layers cache API keys, users by id, and `GET /api/*` JSON responses keyed by path, query, and bearer token. Any successful `POST`/`PATCH`/`PUT`/`DELETE` under `/api/*` or `/auth/*` clears it.

## Scores (out of 100)

Weights: build/correctness 25, API coverage 20, runtime performance 20, security 15, feature completeness 10, deployment readiness 10.

| Category | Weight | Laravel panel | `rust-api` |
|---|---:|---:|---:|
| Build and correctness | 25 | 25 | 23 (0 errors, 0 warnings; tested endpoints match) |
| API coverage | 20 | 20 (263 API routes) | 3 (23 of 263 API routes) |
| Runtime performance | 20 | 7 (39-86 ms p50, 21-40 RPS) | 20 (2-4 ms p50, 3,100-5,200 RPS with RAM cache) |
| Security | 15 | 14 (Sanctum, ACL, throttle, 2FA, IP allowlist) | 8 (API-key auth, ACL, IP allowlist; no rate limit/2FA/session auth) |
| Feature completeness | 10 | 10 (panel UI, Wings, admin/client APIs) | 2 (core client + application read/write subset) |
| Deployment readiness | 10 | 9 (runs, builds assets, Dockerfile, tests) | 4 (release binary runs on MySQL or MongoDB with RAM cache; no rate limit, no tests, no container image) |
| **Total** | **100** | **85** | **60** |

`rust-backend` is not scored; it is not an API.

## Verdict

- **Performance:** the Rust core API with the RAM cache is much faster than Laravel on these endpoints: 3,100-5,200 RPS vs 21-40 RPS at 16 clients, and about 90x-250x throughput. MySQL and MongoDB perform the same on cached reads. The cache itself gives 3.7x-15.2x over uncached Rust.
- **Feature parity:** Rust still covers 23 of 263 API routes and none of the panel UI, Wings integration, file/database/schedule/backup management, admin API, or background jobs. The original backend is still needed for everything outside the table above.
- **Recommendation:** use the Rust service for these read-heavy endpoints with either MySQL or MongoDB. Keep Laravel as the panel until the remaining routes, rate limiting, and background features are ported and tested.

## Reproduce

```bash
# 1. Build Rust (both binaries)
cargo build --release --manifest-path rust-api/Cargo.toml --bins

# 2. Optional: copy MySQL data to MongoDB for the Mongo backend
cd /workspace/chats/a42b256550adcfb61818612a
/tmp/floud/target-rust/release/migrate-mongo \
  'mysql://pterodactyl:floud-local-pass@127.0.0.1:3306/panel' \
  'mongodb://127.0.0.1:27017/panel'

# 3. Start Rust on different backends/cache layers
export DATABASE_DRIVER=sql DATABASE_URL='mysql://pterodactyl:floud-local-pass@127.0.0.1:3306/panel'
PORT=8000 CACHE_LAYER=ram /tmp/floud/target-rust/release/rust-api &
DATABASE_DRIVER=mongo DATABASE_URL='mongodb://127.0.0.1:27017/panel' PORT=8001 CACHE_LAYER=ram /tmp/floud/target-rust/release/rust-api &
CACHE_LAYER=redis REDIS_URL='redis://127.0.0.1:6379' PORT=8002 /tmp/floud/target-rust/release/rust-api &

# 4. Benchmark any stack with fresh client/app API keys
CLIENT_TOKEN=<ptlc_...> APP_TOKEN=<ptla_...> BENCH_PORT=8000 BENCH_OUT=/tmp/floud/bench-rust-sql-cache.json node scripts/benchmark-api.mjs
CLIENT_TOKEN=<ptlc_...> APP_TOKEN=<ptla_...> BENCH_PORT=8001 BENCH_OUT=/tmp/floud/bench-rust-mongo-cache.json node scripts/benchmark-api.mjs
```

`scripts/benchmark-api.mjs` takes `BENCH_PORT`, `BENCH_HOST`, `BENCH_OUT`, `BENCH_THROUGHPUT_MS`, `BENCH_CONCURRENCY`, and `BENCH_INCLUDE_LOGIN=1` (Laravel HTML login page).
