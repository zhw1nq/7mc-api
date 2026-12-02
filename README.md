# 7mc-api

High-performance Rust backend for 7-Màu Community CS2 game servers and web portal integrations.

## Stack

- **Runtime & Web**: Rust Edition 2024, `tokio`, `axum` 0.8 (`ws`), `socketioxide`, `tower`, `tower-http`, `tower_governor`
- **Performance**: `mimalloc`, `sonic-rs` (SIMD JSON), fat LTO release profile
- **Data & Cache**: `sqlx` (MariaDB/MySQL driver with `rustls`), `fred` (Redis), `moka` (L1 cache)
- **Docs & Validation**: `utoipa`, `utoipa-axum`, `utoipa-swagger-ui`, `utoipa-scalar`, `garde`, `axum-valid`
- **Auth & Telemetry**: `jsonwebtoken`, `argon2`, `sha2`, `subtle`, `reqwest`, `twilight-gateway`, `tracing`

## Configuration

Copy `.env.example` to `.env.development`, `.env.production`, or `.env` and fill in required values. `AppConfig::from_env()` loads environment variables in priority order (process env -> `.env.local` -> `.env.<APP_ENV>` -> `.env`) and refuses to boot if any required variable is missing or empty (`APP_ENV` defaults to `development` in debug builds and `production` in release builds via `Cargo.toml` metadata):

```bash
cp .env.example .env.development
```

Currently required by core startup:

- `APP_ENV` (`development` or `production`)
- `APP_MODES` (comma-separated: `public,internal,server`, single mode like `server`, or `all`)
- `APP_HOST` (e.g. `0.0.0.0`)
- `APP_PORT` (default `3110` in `.env.example`)
- `APP_NAME` (`7mc-api`)
- `APP_URL` (e.g. `http://localhost:3110`)
- `CORS_ORIGINS` (comma-separated origins, e.g. `http://localhost:3000,http://localhost:5173`)
- `DATABASE_URL` (e.g. `mysql://user:password@127.0.0.1:3306/db_name`)
- `DATABASE_MAX_CONNECTIONS` (e.g. `20`)
- `SWAGGER_ENABLED` (`true` for dev, `false` recommended in production)

Optional tracing override:

- `RUST_LOG` (defaults to `debug` compact output in non-production and `info` JSON output when `APP_ENV=production`)

## Database & Migrations

Migrations live in `migrations/` as reversible `.up.sql` / `.down.sql` pairs using `CREATE TABLE IF NOT EXISTS` and are embedded into the binary at compile time via `sqlx::migrate!`. Running the server normally **does not** execute migrations at startup.

- **Run / inspect / revert migrations in development** (automatically loads `.env.development` via `AppConfig`):

```bash
cargo run -- migrate
cargo run -- migrate status
cargo run -- migrate revert
```

- **Run migrations in production** (after building release binary, loads `.env.production` or `APP_ENV=production`):

```bash
./7mc-api migrate
./7mc-api migrate status
```

- **Existing live MariaDB**: Do not run destructive migrations; all `.up.sql` definitions are guarded with `IF NOT EXISTS` to stay compatible with existing tables.

## Development & Testing

### 1. Run in Dev Mode

Ensure MariaDB is running and `.env` is configured, then start the server:

```bash
cargo run
```

To customize log verbosity:

```bash
RUST_LOG=debug,http=debug,tower_http=warn,sqlx=warn cargo run
```

### 2. Verify Endpoints Locally

Once `Server started` appears in the logs (default port `3110`):

```bash
curl -s http://localhost:3110/
curl -s http://localhost:3110/v2/health
curl -s http://localhost:3110/internal/health
curl -s http://localhost:3110/server/health
```

You can also run a single mode locally to test isolation:

```bash
APP_MODES=public cargo run
APP_MODES=internal APP_PORT=3112 cargo run
APP_MODES=server APP_PORT=3113 cargo run
```

When `SWAGGER_ENABLED=true`, interactive API docs are served at:

- Swagger UI: `http://localhost:3110/docs`
- Scalar UI: `http://localhost:3110/scalar`

### 3. Checks & Tests

```bash
cargo check
cargo test
cargo fmt --check
cargo clippy --all-targets
```

Use `--offline` if dependencies are already cached locally and network access is disabled:

```bash
cargo check --offline
```

## Production Build & Deployment

### 1. Build Release Binary

The `[profile.release]` configuration in `Cargo.toml` enables `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, and `strip = "debuginfo"`:

```bash
cargo build --release
```

Compiled binary path:

```text
target/release/7mc-api
```

### 2. Production Environment

On the target server, create an environment file (do not commit secrets) with production values:

```dotenv
APP_ENV=production
APP_HOST=127.0.0.1
APP_PORT=3110
APP_NAME=7mc-api
APP_URL=https://api.example.com
CORS_ORIGINS=https://portal.example.com
DATABASE_URL=mysql://user:password@127.0.0.1:3306/prod_db
DATABASE_MAX_CONNECTIONS=20
SWAGGER_ENABLED=false
RUST_LOG=info
```

Setting `APP_ENV=production` switches logs to structured JSON and hides internal database/system error details in HTTP responses.

### 3. Run with systemd

Copy the binary and `.env` to a dedicated directory (e.g. `/opt/7mc-api/`):

```bash
sudo mkdir -p /opt/7mc-api
sudo cp target/release/7mc-api /opt/7mc-api/7mc-api
sudo chmod +x /opt/7mc-api/7mc-api
```

Example `/etc/systemd/system/7mc-api.service`:

```ini
[Unit]
Description=7mc-api (7-Màu Community Backend)
After=network-online.target mariadb.service
Wants=network-online.target

[Service]
Type=simple
WorkingDirectory=/opt/7mc-api
EnvironmentFile=/opt/7mc-api/.env
ExecStart=/opt/7mc-api/7mc-api
Restart=on-failure
RestartSec=3
KillSignal=SIGTERM
TimeoutStopSec=15

[Install]
WantedBy=multi-user.target
```

Enable and manage the service (`7mc-api` handles `SIGTERM` and `SIGINT` for graceful shutdown):

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now 7mc-api
sudo systemctl status 7mc-api
journalctl -u 7mc-api -f
```

### 4. Reverse Proxy & Health Probe

Point Nginx/Caddy to `127.0.0.1:3110` and configure load balancer or uptime checks per enabled mode:

- Public: `GET /v2/health`
- Internal: `GET /internal/health`
- Server: `GET /server/health`
