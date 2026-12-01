use std::time::Duration;

use reqwest::Client;
use reqwest::redirect::Policy;

use crate::infra::config::AppConfig;

pub fn build_client(config: &AppConfig) -> Result<Client, reqwest::Error> {
    let max_timeout_ms = config
        .steam
        .request_timeout_ms
        .max(config.discord.request_timeout_ms)
        .max(config.faceit.request_timeout_ms)
        .max(config.cs2.request_timeout_ms)
        .max(config.vipcore.request_timeout_ms);

    Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_millis(max_timeout_ms))
        .pool_idle_timeout(Duration::from_secs(90))
        .pool_max_idle_per_host(32)
        .user_agent(format!("{}/{}", config.app_name, config.app_version))
        .build()
}

pub fn build_proxy_client(config: &AppConfig) -> Result<Client, reqwest::Error> {
    Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .redirect(Policy::none())
        .pool_idle_timeout(Duration::from_secs(60))
        .pool_max_idle_per_host(16)
        .user_agent(format!("{}/{}", config.app_name, config.app_version))
        .build()
}
