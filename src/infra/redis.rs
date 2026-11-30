use std::time::{Duration, Instant};

use fred::prelude::*;
use fred::types::config::{ConnectionConfig, PerformanceConfig};
use fred::types::{ClusterHash, CustomCommand};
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

    pub async fn scan_keys(&self, pattern: &str) -> Vec<String> {
        if !self.pool.is_connected() {
            return Vec::new();
        }
        let full_pattern = self.prefixed(pattern);
        let cmd = CustomCommand::new("SCAN", ClusterHash::Random, false);
        let mut cursor = String::from("0");
        let mut found = Vec::new();

        loop {
            let args = vec![
                cursor.clone(),
                String::from("MATCH"),
                full_pattern.clone(),
                String::from("COUNT"),
                String::from("250"),
            ];
            match self
                .pool
                .custom::<(String, Vec<String>), _>(cmd.clone(), args)
                .await
            {
                Ok((next_cursor, batch)) => {
                    for full_key in batch {
                        let key = full_key
                            .strip_prefix(&self.key_prefix)
                            .unwrap_or(&full_key)
                            .to_owned();
                        found.push(key);
                    }
                    if next_cursor == "0" {
                        break;
                    }
                    cursor = next_cursor;
                }
                Err(err) => {
                    tracing::warn!(error = %err, pattern, "Redis SCAN failed");
                    break;
                }
            }
        }

        found
    }

    pub async fn del_keys(&self, keys: &[String]) -> u64 {
        if !self.pool.is_connected() || keys.is_empty() {
            return 0;
        }
        let mut deleted = 0_u64;
        for chunk in keys.chunks(200) {
            let full_keys: Vec<String> = chunk.iter().map(|key| self.prefixed(key)).collect();
            match self.pool.del::<u64, _>(full_keys).await {
                Ok(count) => {
                    deleted = deleted.saturating_add(count);
                }
                Err(err) => {
                    tracing::warn!(error = %err, "Redis batch DEL failed");
                }
            }
        }
        deleted
    }
}
