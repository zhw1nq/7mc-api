use sqlx::MySqlPool;

use crate::features::vipcore::model::VipcorePlayerModelRow;

pub async fn find_player_model_by_steam_id(
    pool: &MySqlPool,
    steam_id: &str,
) -> Result<Option<VipcorePlayerModelRow>, sqlx::Error> {
    sqlx::query_as::<_, VipcorePlayerModelRow>(
        "SELECT steam_id, model_ct, model_t, last_selected_at FROM igame_vipcore_models WHERE steam_id = ? LIMIT 1",
    )
    .bind(steam_id)
    .fetch_optional(pool)
    .await
}
