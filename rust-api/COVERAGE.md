# Floud Laravel → Rust coverage

Last scan: 2026-12-31, from `php artisan route:list --json` on the Laravel app in this repository.

## What the Laravel backend contains

| Area | Files / routes | Rust status |
| --- | --- | --- |
| PHP source under `app/`, `routes/`, `config/`, `database/` | 983 PHP files, ~57k lines | Ported partially (see below) |
| Admin API (`/api/admin/*`) | 133 route entries | **Not ported** |
| Client API (`/api/client/*`) | 76 route entries | **Partially ported** (14 routes) |
| Application API (`/api/application/*`) | 42 route entries | **Partially ported** (24 routes) |
| Daemon / remote API (`/api/remote/*`, `/api/backups/*`, `/api/sftp/*`) | 12 route entries | **Not ported** |
| Panel web routes, login/session/2FA, `/auth/*` | 15 route entries | **Not ported** (Rust has its own `/auth/*` JSON helpers) |
| **Total Laravel route entries** | **278** | **38 / 263 API entries ported** |

### Admin API breakdown (133, none in Rust)

`servers` 25, `eggs` 19, `nodes` 19, `extensions` 11, `mounts` 9, `users` 9, `themes` 8, `settings` 7, `database-hosts` 6, `locations` 6, `api-keys` 5, `tags` 5, `activity` 2, `languages` 1, `version` 1.

### Client API breakdown (76 total, 14 in Rust)

`servers` 57 (files, databases, schedules, network, subusers, backups, startup, settings, websocket, resources, logs, activity, power, command), `account` 16 (email, password, avatar, activity, API keys, two-factor, SSH keys), `client` 1, `permissions` 1, `extension-progress` 1.

Implemented in Rust:
- `GET /api/client`
- `GET /api/client/permissions`
- `GET /api/client/account`
- `GET /api/client/account/api-keys`, `POST /api/client/account/api-keys`, `DELETE /api/client/account/api-keys/{identifier}`
- `GET /api/client/servers/{server}`
- `POST /api/client/servers/{server}/power`
- `POST /api/client/servers/{server}/command`
- `GET /api/client/servers/{server}/startup`
- `GET /api/client/servers/{server}/network/allocations`
- `GET /api/client/servers/{server}/users`
- `GET /api/client/servers/{server}/schedules`, `GET /api/client/servers/{server}/schedules/{schedule}`

### Application API breakdown (42 total, 24 in Rust)

`servers` 17, `nodes` 10, `users` 6, `locations` 6, `eggs` 2, `tags` 2.

Implemented in Rust:
- `GET/POST /api/application/users`, `GET/PATCH/DELETE /api/application/users/{user}`
- `GET /api/application/servers`, `GET/DELETE /api/application/servers/{server}`, `DELETE /api/application/servers/{server}/force`
- `GET/POST /api/application/locations`, `GET/PATCH/PUT/DELETE /api/application/locations/{location}`
- `GET /api/application/nodes`, `GET /api/application/nodes/{node}`, `GET /api/application/nodes/{node}/allocations`
- `GET /api/application/eggs`, `GET /api/application/eggs/{egg}` (filters `name`/`tag`, sort `id`/`name`, includes `tags`/`variables`)
- `GET /api/application/tags`, `GET /api/application/tags/{tag}` (filters `name`/`slug`/`legacy_nest_id`, sort `id`/`name`/`slug`, includes `eggs`/`nodes`)
- `GET /api/application/users/external/{external_id}`, `GET /api/application/servers/external/{external_id}`

### Daemon API breakdown (12, none in Rust)

`servers` 7, `backups` 3, `activity` 1, `sftp` 1.

## Not converted yet

- The remaining 225 Laravel API route entries (all admin API, all daemon API, remaining application API, remaining client API).
- Panel web UI routes, browser session auth, 2FA flow pages.
- Laravel features that are not HTTP routes: queues/jobs, scheduled tasks, mail/SMTP notifications (`app/Notifications`, `Mail`), activity logging (`activity_log` writes, `Activity::event(...)`), Wings/database/schedule/backup actions, egg install scripts, extension/theme systems, server transfer/install, subuser management, audit logs.
- `rust-api` is **not yet a full replacement** for the Laravel backend. Laravel is still running and unchanged.

## Auth implemented in Rust

### Opaque user tokens (`/auth/*`)

- `POST /auth/login` — email or username + password (bcrypt hash shared with Laravel). Returns `{access_token, token_type: "Bearer", expires_in}`.
- `POST /auth/register` — creates a standard user and returns the same envelope (HTTP 201).
- `GET /auth/me` — resolves the `Authorization: Bearer floud_...` token to the user.
- `POST /auth/logout` — revokes the current token (HTTP 204).
- Token format: `floud_` + 32 random bytes (256 bits) encoded as unpadded base64url (49 chars total). Tokens are generated with the OS CSPRNG.
- Storage: only the SHA-256 hex digest is stored (`floud_tokens` table on MySQL, `floud_tokens` collection with a unique index on `token_hash` on MongoDB). The plaintext token never touches the database or logs.
- Lifetime: `TOKEN_TTL_SECONDS` (default `2592000`, 30 days). Expired tokens are rejected and rows are checked on every request; logout deletes the row immediately.
- Old JWT tokens and the `jsonwebtoken` dependency were removed.

### API keys

- New account keys created through `POST /api/client/account/api-keys` use identifier prefix `floudc_` and a 32-char secret (`floudc_` + 9 random chars = 16-char identifier, then secret). The full key is `identifier + secret` (48 chars). The response keeps Laravel's shape: `attributes.identifier` is the 16-char identifier and `meta.secret_token` is the 32-char secret (the panel prepends the identifier).
- Application keys use prefix `flouda_` (Laravel's `ptla_` renamed). No Rust endpoint creates application keys yet; the Rust auth layer accepts `flouda_` identifiers for `key_type = 2` rows.
- Legacy `ptlc_` and `ptla_` keys already in the database keep working.
- A token's prefix family must match the stored `key_type` (`floudc_`/`ptlc_` → 1, `flouda_`/`ptla_` → 2); mismatches are rejected as unauthenticated.
- Key secrets are encrypted with Laravel's `Crypt::encrypt()` format (PHP-serialized string, AES-256-CBC, HMAC-SHA256) using `APP_KEY`; keys created by Rust can be decrypted by Laravel and vice versa. Keys are still looked up by the 16-char identifier and compared in constant time, with expiry and `allowed_ips` enforcement.

## Latest parity batch (2026-12-31)

Added 12 read routes (application eggs, tags, external IDs, node allocations; client startup, network allocations, subusers, schedules). 34 requests were compared byte-for-byte (deep JSON) against Laravel across all 5 runtime modes (SQL/RAM, Mongo/RAM, SQL/Redis, Mongo/Redis, SQL/no cache): 34/34 identical after normalizing Laravel's debug-only error trace fields and pagination links. The Mongo migration now imports full egg, tag, subuser, schedule and task data.

## Configuration

See `.env.example`. Required: `APP_KEY`, `DATABASE_URL`. Selected with `DATABASE_DRIVER=sql|mongo`, `CACHE_LAYER=none|ram|redis`, `PORT`. User token lifetime: `TOKEN_TTL_SECONDS`.
