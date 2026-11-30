use std::sync::Arc;

use sqlx::MySqlPool;

use crate::infra::config::AppConfig;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<AppConfig>,
    pub db: MySqlPool,
}

impl AppState {
    pub fn new(config: AppConfig, db: MySqlPool) -> Self {
        Self {
            config: Arc::new(config),
            db,
        }
    }
}
