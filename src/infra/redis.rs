use std::time::{Duration, Instant};

use fred::prelude::*;
use fred::types::config::{ConnectionConfig, PerformanceConfig};
use fred::types::{ClusterHash, CustomCommand};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::infra::config::AppConfig;

#[derive(Clone, Copy, Debug)]
pub struct RedisUnavailable;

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
        self.get_raw_checked(key).await.ok().flatten()
    }

    pub async fn get_raw_checked(&self, key: &str) -> Result<Option<String>, RedisUnavailable> {
        if !self.pool.is_connected() {
            return Err(RedisUnavailable);
        }
        let full_key = self.prefixed(key);
        match self.pool.get::<Option<String>, _>(full_key).await {
            Ok(val) => Ok(val),
            Err(err) => {
                tracing::warn!(error = %err, key, "Redis read failed");
                Err(RedisUnavailable)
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
        self.write_json(key, value, Some(Expiration::EX(ttl_secs)))
            .await;
    }

    pub async fn set_raw(&self, key: &str, value: &str, ttl_secs: i64) {
        if !self.pool.is_connected() {
            return;
        }
        let full_key = self.prefixed(key);
        if let Err(err) = self
            .pool
            .set::<(), _, _>(
                full_key,
                value,
                Some(Expiration::EX(ttl_secs.max(1))),
                None,
                false,
            )
            .await
        {
            tracing::warn!(error = %err, key, "Redis raw write failed");
        }
    }

    pub async fn set_if_absent(
        &self,
        key: &str,
        value: &str,
        ttl_secs: i64,
    ) -> Result<bool, RedisUnavailable> {
        if !self.pool.is_connected() {
            return Err(RedisUnavailable);
        }
        let full_key = self.prefixed(key);
        match self
            .pool
            .set::<Option<String>, _, _>(
                full_key,
                value,
                Some(Expiration::EX(ttl_secs.max(1))),
                Some(SetOptions::NX),
                false,
            )
            .await
        {
            Ok(resp) => Ok(resp.is_some()),
            Err(err) => {
                tracing::warn!(error = %err, key, "Redis conditional NX write failed");
                Err(RedisUnavailable)
            }
        }
    }

    pub async fn set_json_persistent<T: Serialize + Sync>(&self, key: &str, value: &T) {
        self.write_json(key, value, None).await;
    }

    async fn write_json<T: Serialize + Sync>(
        &self,
        key: &str,
        value: &T,
        expiration: Option<Expiration>,
    ) {
        if !self.pool.is_connected() {
            return;
        }
        let Ok(payload) = sonic_rs::to_string(value) else {
            return;
        };
        let full_key = self.prefixed(key);
        if let Err(err) = self
            .pool
            .set::<(), _, _>(full_key, payload, expiration, None, false)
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
        let script = "local v = redis.call('INCR', KEYS[1]); if v == 1 or redis.call('TTL', KEYS[1]) == -1 then redis.call('EXPIRE', KEYS[1], tonumber(ARGV[1])); end; return v";
        let cmd = CustomCommand::new("EVAL", ClusterHash::Random, false);
        let args = vec![
            String::from(script),
            String::from("1"),
            full_key,
            ttl_secs.max(1).to_string(),
        ];
        match self.pool.custom::<i64, _>(cmd, args).await {
            Ok(count) => u64::try_from(count.max(0)).ok(),
            Err(err) => {
                tracing::warn!(error = %err, key, "Redis atomic INCR failed");
                None
            }
        }
    }

    pub async fn decr(&self, key: &str) {
        if !self.pool.is_connected() {
            return;
        }
        let full_key = self.prefixed(key);
        let script = "local v = redis.call('DECR', KEYS[1]); if v <= 0 then redis.call('DEL', KEYS[1]); return 0; end; return v";
        let cmd = CustomCommand::new("EVAL", ClusterHash::Random, false);
        let args = vec![String::from(script), String::from("1"), full_key];
        if let Err(err) = self.pool.custom::<i64, _>(cmd, args).await {
            tracing::warn!(error = %err, key, "Redis atomic DECR failed");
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

    #[allow(clippy::cast_precision_loss)]
    pub async fn write_unprefixed_and_publish(
        &self,
        sets: &[(&str, &str, i64)],
        zadd_pair: (&str, i64, &str),
        publishes: &[(&str, &str)],
    ) -> Result<(), RedisUnavailable> {
        if !self.pool.is_connected() {
            return Err(RedisUnavailable);
        }

        let pipe = self.pool.next().pipeline();
        for &(key, value, ttl_secs) in sets {
            if let Err(err) = pipe
                .set::<(), _, _>(key, value, Some(Expiration::EX(ttl_secs)), None, false)
                .await
            {
                tracing::warn!(error = %err, key, "Redis pipeline SET queue failed");
                return Err(RedisUnavailable);
            }
        }

        let (zset_key, score_ms, member) = zadd_pair;
        if let Err(err) = pipe
            .zadd::<(), _, _>(
                zset_key,
                None,
                None,
                false,
                false,
                (score_ms as f64, member),
            )
            .await
        {
            tracing::warn!(error = %err, key = zset_key, "Redis pipeline ZADD queue failed");
            return Err(RedisUnavailable);
        }

        for &(channel, payload) in publishes {
            if let Err(err) = pipe.publish::<(), _, _>(channel, payload).await {
                tracing::warn!(error = %err, channel, "Redis pipeline PUBLISH queue failed");
                return Err(RedisUnavailable);
            }
        }

        for result in pipe.try_all::<Value>().await {
            if let Err(err) = result {
                tracing::warn!(error = %err, "Redis bridge pipeline execution failed");
                return Err(RedisUnavailable);
            }
        }

        Ok(())
    }

    pub async fn reap_unprefixed_zset_and_keys(
        &self,
        zset_key: &str,
        cutoff_ms: i64,
        key_prefix: &str,
        key_suffixes: &[&str],
    ) -> Result<Vec<String>, RedisUnavailable> {
        if !self.pool.is_connected() {
            return Err(RedisUnavailable);
        }

        let script = "local dead = redis.call('ZRANGEBYSCORE', KEYS[1], '-inf', ARGV[1]); if #dead > 0 then redis.call('ZREMRANGEBYSCORE', KEYS[1], '-inf', ARGV[1]); for _, sid in ipairs(dead) do for i = 3, #ARGV do redis.call('DEL', ARGV[2] .. sid .. ARGV[i]); end; end; end; return dead";
        let cmd = CustomCommand::new("EVAL", ClusterHash::Random, false);
        let mut args = Vec::with_capacity(4 + key_suffixes.len());
        args.push(String::from(script));
        args.push(String::from("1"));
        args.push(zset_key.to_owned());
        args.push(cutoff_ms.to_string());
        args.push(key_prefix.to_owned());
        for suffix in key_suffixes {
            args.push((*suffix).to_owned());
        }

        match self.pool.custom::<Vec<String>, _>(cmd, args).await {
            Ok(dead_ids) => Ok(dead_ids),
            Err(err) => {
                tracing::warn!(error = %err, zset_key, "Redis bridge reap EVAL failed");
                Err(RedisUnavailable)
            }
        }
    }

    pub async fn publish_batch(&self, messages: &[(&str, &str)]) -> Result<(), RedisUnavailable> {
        if !self.pool.is_connected() || messages.is_empty() {
            return if messages.is_empty() {
                Ok(())
            } else {
                Err(RedisUnavailable)
            };
        }

        let pipe = self.pool.next().pipeline();
        for &(channel, payload) in messages {
            if let Err(err) = pipe.publish::<(), _, _>(channel, payload).await {
                tracing::warn!(error = %err, channel, "Redis pipeline PUBLISH queue failed");
                return Err(RedisUnavailable);
            }
        }

        for result in pipe.try_all::<Value>().await {
            if let Err(err) = result {
                tracing::warn!(error = %err, "Redis publish batch failed");
                return Err(RedisUnavailable);
            }
        }

        Ok(())
    }
}
