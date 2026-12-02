use sqlx::MySqlPool;

#[derive(Debug, sqlx::FromRow)]
pub struct PlayerLookupRow {
    pub display_username: Option<String>,
    pub discord_id: Option<String>,
}

pub async fn find_player_by_steam_id64(
    pool: &MySqlPool,
    steam_id64: &str,
) -> Result<Option<PlayerLookupRow>, sqlx::Error> {
    sqlx::query_as::<_, PlayerLookupRow>(
        "SELECT u.display_username, dp.discord_id \
         FROM steam_profile sp \
         INNER JOIN `user` u ON u.id = sp.user_id \
         LEFT JOIN discord_profile dp ON dp.user_id = sp.user_id \
         WHERE sp.steam_id_64 = ? \
         LIMIT 1",
    )
    .bind(steam_id64)
    .fetch_optional(pool)
    .await
}
