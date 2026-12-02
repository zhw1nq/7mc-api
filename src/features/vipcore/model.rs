use chrono::{DateTime, Utc};

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct VipcorePlayerModelRow {
    pub steam_id: String,
    pub model_ct: Option<String>,
    pub model_t: Option<String>,
    pub last_selected_at: Option<DateTime<Utc>>,
}
