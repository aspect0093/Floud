# Running Floud locally

Floud is the Pterodactyl panel renamed for this project. The panel is a PHP
(Laravel) backend with a Vite/React frontend.

## Requirements

- PHP 8.3+ with the extensions required by `composer.json` (`intl`, `mbstring`,
  `pdo`, `pdo_mysql` or `pdo_sqlite`, `zip`, `xml`, `curl`, `bcmath`, and the
  usual extensions). The `mysql` client must also be available for the fresh
  install schema load.
- Composer 2
- Node.js 22.12+ and npm
- MariaDB or MySQL (SQLite is rejected by the 2.x migration guard for fresh
  installs)

## First run

```bash
composer install

cp .env.example .env
# Edit .env:
#   APP_NAME=Floud
#   APP_URL=http://localhost:8000
#   DB_* pointing at your MariaDB/MySQL database and user
#   RECAPTCHA_ENABLED=false
#   CACHE_STORE=file
#   SESSION_DRIVER=file
#   QUEUE_CONNECTION=sync

php artisan key:generate
php artisan migrate --force
php artisan db:seed
```

Create the first admin user:

```bash
php artisan tinker --execute='\Pterodactyl\Models\User::updateOrCreate(["email" => "admin@localhost"], ["username" => "admin", "name_first" => "Admin", "name_last" => "User", "password" => "password", "root_admin" => true]);'
```

Build the frontend and start the backend:

```bash
npm ci
npm run build

php artisan serve --host=0.0.0.0 --port=8000
```

Open <http://localhost:8000> and sign in with `admin@localhost` / `password`
(for a local development instance only; change the password afterward).

If `php artisan serve` is not using the same PHP binary/ini as your CLI, use:

```bash
php -S 0.0.0.0:8000 -t public public/index.php
```

## Seeing changes live

- **PHP/Blade/routes:** edits are picked up by the development server on the
  next request; refresh the browser. If you use PHP-FPM, reload PHP-FPM.
- **Frontend:** run Vite's build watcher in a second terminal:

  ```bash
  npm run watch
  ```

  This rebuilds `public/assets` and its manifest whenever a source file changes.
  Refresh the page to load the new hashed assets. This project's custom asset
  service reads the production manifest, so HMR is not wired in by default.
- **Queues:** if `.env` uses `QUEUE_CONNECTION=database`, run
  `php artisan queue:listen` in another terminal. With `sync`, jobs run inline.
- **Schema changes:** run `php artisan migrate --force` after adding migrations.

To make frontend and backend changes feel instant, keep two terminals (or tmux
panes) running the server and `npm run watch`.

## Keeping it running

For a long-lived local session, use `tmux`, `screen`, `systemd`, or a process
manager. For example:

```bash
tmux new -s floud
# run the artisan server in one pane and npm run watch in another
```

`php artisan serve` is a development server. For production, use nginx or Apache
with PHP-FPM, run `php artisan migrate --force`, and build assets with
`npm run build`. Do not expose the development server directly to the public
internet.

If the panel is on another machine and you want to reach it from your local
browser, use an SSH tunnel:

```bash
ssh -L 8000:127.0.0.1:8000 user@server-host
```

then open <http://localhost:8000>. For a public URL without port forwarding, use
a tunnel such as Cloudflare Tunnel or ngrok pointing at
`http://127.0.0.1:8000`, and update `APP_URL` to that URL.