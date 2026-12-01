use std::collections::HashSet;
use std::time::{Duration, Instant};

use sqlx::MySqlPool;
use sqlx::migrate::{AppliedMigration, Migrate, MigrateError, Migrator};
use sqlx::mysql::MySqlPoolOptions;

use crate::infra::config::AppConfig;

const MIGRATIONS_TABLE: &str = "_sqlx_migrations";

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

#[derive(Debug)]
pub struct MigrationEntryStatus {
    pub version: i64,
    pub description: String,
    pub applied: bool,
}

fn pool_options(config: &AppConfig, acquire_timeout: Duration) -> MySqlPoolOptions {
    let max_connections = config.database_max_connections.max(1);
    let min_connections = (max_connections / 4).clamp(1, 5).min(max_connections);
    MySqlPoolOptions::new()
        .max_connections(max_connections)
        .min_connections(min_connections)
        .acquire_timeout(acquire_timeout)
        .idle_timeout(Duration::from_secs(300))
        .max_lifetime(Duration::from_mins(30))
}

pub async fn connect(config: &AppConfig) -> Result<MySqlPool, sqlx::Error> {
    pool_options(config, Duration::from_secs(10))
        .connect(&config.database_url)
        .await
}

pub fn connect_lazy(
    config: &AppConfig,
    acquire_timeout: Duration,
) -> Result<MySqlPool, sqlx::Error> {
    pool_options(config, acquire_timeout).connect_lazy(&config.database_url)
}

pub async fn ping(pool: &MySqlPool) -> Result<u64, sqlx::Error> {
    let started = Instant::now();
    sqlx::query("SELECT 1").execute(pool).await?;
    let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(elapsed)
}

pub async fn migrate(pool: &MySqlPool) -> Result<(), MigrateError> {
    MIGRATOR.run(pool).await
}

pub async fn migration_status(pool: &MySqlPool) -> Result<Vec<MigrationEntryStatus>, MigrateError> {
    let applied = fetch_applied_migrations(pool).await?;
    let applied_versions: HashSet<i64> = applied.into_iter().map(|entry| entry.version).collect();

    let entries = MIGRATOR
        .iter()
        .filter(|migration| migration.migration_type.is_up_migration())
        .map(|migration| MigrationEntryStatus {
            version: migration.version,
            description: migration.description.to_string(),
            applied: applied_versions.contains(&migration.version),
        })
        .collect();

    Ok(entries)
}

pub async fn revert_last_migration(pool: &MySqlPool) -> Result<Option<i64>, MigrateError> {
    let applied = fetch_applied_migrations(pool).await?;

    let Some(last) = applied.last() else {
        return Ok(None);
    };

    let target_version = if applied.len() >= 2 {
        applied[applied.len() - 2].version
    } else {
        0
    };

    MIGRATOR.undo(pool, target_version).await?;
    Ok(Some(last.version))
}

async fn fetch_applied_migrations(pool: &MySqlPool) -> Result<Vec<AppliedMigration>, MigrateError> {
    let mut conn = pool.acquire().await?;
    conn.ensure_migrations_table(MIGRATIONS_TABLE).await?;
    conn.list_applied_migrations(MIGRATIONS_TABLE).await
}
