use crate::infra::config::AppConfig;

pub fn is_auth_skipped(config: &AppConfig) -> bool {
    config.is_development() && config.auth_dev_skip
}

pub fn warn_if_enabled(config: &AppConfig) {
    if is_auth_skipped(config) {
        tracing::warn!("AUTH_DEV_SKIP is enabled in development mode; auth guards are bypassed");
    }
}
