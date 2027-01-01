# Original (PHP/Laravel) vs Rust Backend

The Rust API is a fast, MySQL-backed reimplementation of the **core** client and application API of the panel. It connects to the same MySQL database as Laravel and accepts the same Laravel-issued API keys. It is not a full port of the 983-file panel; see "Coverage" below.

## Project layout

| Layer | Laravel panel (original, untouched) | `rust-api/` |
|---|---|---|
| HTTP routes | `routes/api-client.php`, `routes/api-application.php`, `routes/auth.php` | `src/api/mod.rs` |
| Controllers | `app/Http/Controllers/Api/**` | `src/api/handlers/*.rs` |
| Resources / response shape | `app/Http/Resources/**` | `src/resources.rs` |
| Models / row mapping | `app/Models/*.php` | `src/models.rs` |
| DB access | Eloquent (MySQL) | `src/db/mod.rs` picks MySQL (sqlx) or MongoDB (`src/db/mongo.rs`) at startup |
| Cache | Redis/file cache | `src/cache.rs`: `none`, in-process `ram`, or `redis` (`CACHE_LAYER`) |
| API key decrypt | Laravel `Crypt::decrypt` (AES-256-CBC + HMAC) | `src/crypto.rs` |
| Auth middleware | Sanctum / API key middleware | `src/auth.rs` (`ClientAuth`, `ApplicationAuth` extractors) |
| Error envelope | `app/Exceptions/ApiErrorResponse.php` | `src/error.rs` |
| Config | `.env` | `src/config.rs` (reads the same `.env`) |

## Covered routes (23 `/api/*` routes + auth helpers)

| Area | Routes |
|---|---|
| Client | `GET /api/client`, `GET /api/client/permissions`, `GET /api/client/account`, `GET /api/client/servers/{server}`, `POST .../power`, `POST .../command` |
| Application users | `GET/POST /api/application/users`, `GET/PATCH/DELETE /api/application/users/{user}` |
| Application servers | `GET /api/application/servers`, `GET/DELETE /api/application/servers/{server}`, `DELETE .../force` |
| Application locations | `GET/POST /api/application/locations`, `GET/PATCH/PUT/DELETE /api/application/locations/{location}` |
| Application nodes | `GET /api/application/nodes`, `GET /api/application/nodes/{node}` |
| Extra auth | `POST /auth/login`, `POST /auth/register`, `GET /auth/me`, `POST /auth/logout` (opaque `floud_` bearer tokens, SHA-256 hashed at rest; Laravel uses session/Sanctum for the panel UI) |
| Health | `GET /health` |

Laravel serves 263 API routes. Not ported: panel web UI, admin API, remote API, Wings/daemon endpoints, server create/update/suspend/reinstall/transfer, files, databases, schedules, backups, subusers, nests/eggs/database hosts/mounts/allocations management, activity logs, 2FA, extensions, queues, console commands.

## Auth

- API keys: first 16 characters are the `api_keys.identifier`; the rest is compared in constant time with the decrypted `api_keys.token` (Laravel `APP_KEY`, AES-256-CBC + HMAC-SHA256, PHP-serialized string). New account keys use `floudc_` identifiers; application keys use `flouda_`; legacy `ptlc_`/`ptla_` keys keep working. The prefix family must match `key_type`. Expiry and `allowed_ips` are enforced. `GET/POST/DELETE /api/client/account/api-keys` is implemented.
- Account keys (`key_type = 1`) can call client routes and the application routes only when the user is a root admin. Application keys (`key_type = 2`) are rejected on client routes with 403, like Laravel.
- Application routes require `root_admin` and check the `r_*` ACL columns on the key.
- Client server access follows Laravel: owner or subuser row in `subusers`; `meta.user_permissions` is read from the subuser permissions JSON; hidden startup variables and allocation notes require the matching permission.

## Response and error parity

Verified with deep JSON comparison against the live Laravel panel on the same database: `GET /api/client` (owner and subuser), `GET /api/client/servers/{uuid}` (owner and subuser), `GET /api/client/permissions`, and the application list/view endpoints for users, servers, locations, and nodes are identical.

Errors use Laravel's envelope `{"errors":[{code,status,detail,meta}]}`. Known differences: validation `meta` is `{}` (Laravel also includes `source_field` and `rule`), and `meta.resource` uses `APP_URL` instead of the request host.

## Environment settings

The Rust API reads these variables from the environment or `.env` (see `rust-api/.env.example`):

| Variable | Values | Notes |
|---|---|---|
| `DATABASE_DRIVER` | `sql` or `mongo` | Main database. Default `sql`. |
| `DATABASE_URL` | connection URL | **Required; the server will not start without it.** `mysql://user:pass@host:3306/db` for `sql`; `mongodb://host:27017/db` for `mongo` (database name in the URL). |
| `CACHE_LAYER` | `none`, `ram`, `redis` | Default `ram`. |
| `REDIS_URL` | `redis://[:pass@]host:6379[/db]` | Required only when `CACHE_LAYER=redis`. |
| `PORT` | number | Default `8000`. |
| `CACHE_TTL_SECONDS` | number | Default `30`; `0` turns caching off. |
| `APP_KEY`, `APP_URL`, `HOST`, `TOKEN_TTL_SECONDS`, `BCRYPT_ROUNDS`, `DB_POOL_SIZE` | | Optional / shared with Laravel. `TOKEN_TTL_SECONDS` defaults to 30 days. |

Startup stops with a clear message when `DATABASE_URL` is missing, the scheme does not match `DATABASE_DRIVER`, a MongoDB URL has no database name, `DATABASE_DRIVER` or `CACHE_LAYER` has an invalid value, or `CACHE_LAYER=redis` has no `REDIS_URL` (or Redis is unreachable).

MongoDB collections mirror the panel tables: `users`, `api_keys`, `servers`, `nodes`, `locations`, `allocations`, `eggs`, `egg_variables`, `server_variables`, `tags`, `taggables`, `subusers`, and `counters` (for numeric ids). Documents use the same field names as the SQL columns and `_id = id`.

Copy existing MySQL data to MongoDB:

```bash
/tmp/floud/target-rust/release/migrate-mongo <mysql-url> <mongodb-url>
# or: cargo run --release --bin migrate-mongo -- <mysql-url> <mongodb-url>
# or: MIGRATE_SQL_URL=... MIGRATE_MONGO_URL=... migrate-mongo
```

This drops and re-imports the collections above. Run it again after panel changes if you want the MongoDB copy refreshed.

## Cache layers

`CACHE_LAYER` picks `none`, `ram`, or `redis` (`src/cache.rs`). All layers have a TTL (`CACHE_TTL_SECONDS`, default 30; `0` turns caching off):

- Cache API keys by identifier and users by id.
- Cache full `GET /api/*` JSON responses, keyed by path, query, and bearer token.
- Every successful `POST`/`PATCH`/`PUT`/`DELETE` under `/api/*` or `/auth/*` clears the cache.
- `ram` is in-process (64 shards, no network hop) and not shared between processes.
- `redis` uses `REDIS_URL`, stores keys under `rust-api:*`, and clear bumps `rust-api:cache-version` so other apps' keys in the same Redis are not touched.
- Writes made outside the Rust process (Laravel panel or direct DB access) can be stale for up to the TTL.

## Build and run

```bash
cargo check --manifest-path rust-api/Cargo.toml     # 0 errors, 0 warnings
cargo build --release --manifest-path rust-api/Cargo.toml --bins
cd /workspace/chats/a42b256550adcfb61818612a
DATABASE_DRIVER=sql   DATABASE_URL='mysql://user:pass@127.0.0.1:3306/panel' PORT=8000 CACHE_LAYER=ram /tmp/floud/target-rust/release/rust-api
DATABASE_DRIVER=mongo DATABASE_URL='mongodb://127.0.0.1:27017/panel'        PORT=8001 CACHE_LAYER=ram /tmp/floud/target-rust/release/rust-api
DATABASE_DRIVER=sql   DATABASE_URL='mysql://user:pass@127.0.0.1:3306/panel' PORT=8002 CACHE_LAYER=redis REDIS_URL='redis://127.0.0.1:6379' /tmp/floud/target-rust/release/rust-api
DATABASE_DRIVER=sql   DATABASE_URL='mysql://user:pass@127.0.0.1:3306/panel' PORT=8003 CACHE_LAYER=none /tmp/floud/target-rust/release/rust-api
```

Security: opaque `floud_` tokens use 256-bit OS randomness and are stored only as SHA-256 hashes; API key secrets are encrypted with `APP_KEY` in Laravel's `Crypt` format. There is no rate limiter in Rust yet. See `COVERAGE.md` for what is not ported.

MongoDB limits: reads load the users/servers collections and filter in Rust (not indexed at the database level); SQL filters and paginates in the database. The cache covers repeated reads on both backends.

Benchmark results and the full coverage list are in [`../BENCHMARK.md`](../BENCHMARK.md).
