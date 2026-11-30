use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::features::discord::handler as discord_handler;
use crate::features::health::handler as health_handler;
use crate::features::steam::handler as steam_handler;
use crate::infra::config::AppConfig;
use crate::infra::state::AppState;
use crate::web::rate_limit::apply_ip_rate_limit;

pub fn router(config: &AppConfig) -> OpenApiRouter<AppState> {
    let basic_steam_routes = apply_ip_rate_limit(
        OpenApiRouter::new().routes(routes!(steam_handler::get_basic_steam)),
        &config.rate_limits.internal.basic_steam,
    );

    let steam_routes = apply_ip_rate_limit(
        OpenApiRouter::new().routes(routes!(steam_handler::get_internal_profile)),
        &config.rate_limits.internal.steam,
    );

    let steam_avatar_routes = apply_ip_rate_limit(
        OpenApiRouter::new().routes(routes!(steam_handler::get_internal_avatar)),
        &config.rate_limits.internal.steam_avatar,
    );

    let basic_discord_routes = apply_ip_rate_limit(
        OpenApiRouter::new().routes(routes!(discord_handler::get_basic_discord)),
        &config.rate_limits.internal.basic_discord,
    );

    let discord_routes = apply_ip_rate_limit(
        OpenApiRouter::new()
            .routes(routes!(discord_handler::get_gateway_status))
            .routes(routes!(discord_handler::get_internal_profile)),
        &config.rate_limits.internal.discord,
    );

    let discord_avatar_routes = apply_ip_rate_limit(
        OpenApiRouter::new().routes(routes!(discord_handler::get_internal_avatar)),
        &config.rate_limits.internal.discord_avatar,
    );

    OpenApiRouter::new()
        .routes(routes!(health_handler::health_internal))
        .merge(basic_steam_routes)
        .merge(steam_routes)
        .merge(steam_avatar_routes)
        .merge(basic_discord_routes)
        .merge(discord_routes)
        .merge(discord_avatar_routes)
}
