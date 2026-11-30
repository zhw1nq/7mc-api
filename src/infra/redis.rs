use std::time::{Duration, Instant};

use fred::prelude::*;
use fred::types::config::{ConnectionConfig, PerformanceConfig};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::infra::config::AppConfig;

#[derive(Clone)]
pub struct RedisStore {
    pool: Pool,
    key_prefix: String,
}

impl RedisStore {
    pub fn build(config: &AppConfig) -> Result<Self, Error> {
        let mut redis_config = Config::from_url(&config.redis_url)?;
        redis_config.fail_fast = true;

        let perf_config = PerformanceConfig {
            default_command_timeout: Duration::from_millis(800),
            ..Default::default()
        };
        let conn_config = ConnectionConfig {
            connection_timeout: Duration::from_secs(2),
            internal_command_timeout: Duration::from_secs(2),
            max_command_attempts: 1,
            ..Default::default()
        };

        let mut builder = Builder::from_config(redis_config);
        builder
            .set_performance_config(perf_config)
            .set_connection_config(conn_config);
        let pool = builder.build_pool(config.redis_pool_size)?;

        Ok(Self {
            pool,
            key_prefix: config.redis_key_prefix.clone(),
        })
    }

    pub async fn connect(&self) -> Result<u64, Error> {
        self.pool.init().await?;
        let started = Instant::now();
        let _: String = self.pool.ping(None).await?;
        let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        Ok(elapsed)
    }

    pub async fn close(&self) {
        let _ = self.pool.quit().await;
    }

    fn prefixed(&self, key: &str) -> String {
        format!("{}{key}", self.key_prefix)
    }

    pub async fn get_raw(&self, key: &str) -> Option<String> {
        if !self.pool.is_connected() {
            return None;
        }
        let full_key = self.prefixed(key);
        match self.pool.get::<Option<String>, _>(full_key).await {
            Ok(val) => val,
            Err(err) => {
                tracing::warn!(error = %err, key, "Redis read failed");
                None
            }
        }
    }

    pub async fn get_json<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        let raw = self.get_raw(key).await?;
        match sonic_rs::from_str(&raw) {
            Ok(val) => Some(val),
            Err(err) => {
                tracing::warn!(error = %err, key, "Redis JSON parse failed");
                None
            }
        }
    }

    pub async fn set_json<T: Serialize + Sync>(&self, key: &str, value: &T, ttl_secs: i64) {
        if !self.pool.is_connected() {
            return;
        }
        let Ok(payload) = sonic_rs::to_string(value) else {
            return;
        };
        let full_key = self.prefixed(key);
        if let Err(err) = self
            .pool
            .set::<(), _, _>(
                full_key,
                payload,
                Some(Expiration::EX(ttl_secs)),
                None,
                false,
            )
            .await
        {
            tracing::warn!(error = %err, key, "Redis write failed");
        }
    }

    pub async fn incr_with_ttl(&self, key: &str, ttl_secs: i64) -> Option<u64> {
        if !self.pool.is_connected() {
            return None;
        }
        let full_key = self.prefixed(key);
        let _ = self
            .pool
            .set::<bool, _, _>(
                &full_key,
                0_i64,
                Some(Expiration::EX(ttl_secs)),
                Some(SetOptions::NX),
                false,
            )
            .await;

        let count = match self.pool.incr::<u64, _>(&full_key).await {
            Ok(val) => val,
            Err(err) => {
                tracing::warn!(error = %err, key, "Redis INCR failed");
                return None;
            }
        };

        if count == 1 {
            let _ = self.pool.expire::<bool, _>(&full_key, ttl_secs, None).await;
        }
        Some(count)
    }

    pub async fn decr(&self, key: &str) {
        if !self.pool.is_connected() {
            return;
        }
        let full_key = self.prefixed(key);
        match self.pool.decr::<i64, _>(&full_key).await {
            Ok(val) if val <= 0 => {
                let _ = self.pool.del::<i64, _>(&full_key).await;
            }
            Ok(_) => {}
            Err(err) => {
                tracing::warn!(error = %err, key, "Redis DECR failed");
            }
        }
    }
}
