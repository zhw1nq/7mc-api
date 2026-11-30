use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::features::discord::handler as discord_handler;
use crate::features::faceit::handler as faceit_handler;
use crate::features::health::handler as health_handler;
use crate::features::steam::handler as steam_handler;
use crate::infra::config::AppConfig;
use crate::infra::state::AppState;
use crate::web::rate_limit::apply_ip_rate_limit;

pub fn router(config: &AppConfig) -> OpenApiRouter<AppState> {
    let steam_routes = apply_ip_rate_limit(
        OpenApiRouter::new().routes(routes!(steam_handler::get_public_steam_profile)),
        &config.rate_limits.public.steam,
    );

    let steam_avatar_routes = apply_ip_rate_limit(
        OpenApiRouter::new().routes(routes!(steam_handler::get_public_steam_avatar)),
        &config.rate_limits.public.steam_avatar,
    );

    let discord_routes = apply_ip_rate_limit(
        OpenApiRouter::new().routes(routes!(discord_handler::get_public_discord_profile)),
        &config.rate_limits.public.discord,
    );

    let discord_avatar_routes = apply_ip_rate_limit(
        OpenApiRouter::new().routes(routes!(discord_handler::get_public_discord_avatar)),
        &config.rate_limits.public.discord_avatar,
    );

    let faceit_routes = apply_ip_rate_limit(
        OpenApiRouter::new()
            .routes(routes!(faceit_handler::get_public_faceit_profile))
            .routes(routes!(faceit_handler::get_public_faceit_stats))
            .routes(routes!(faceit_handler::get_public_faceit_bans))
            .routes(routes!(faceit_handler::get_public_faceit_history)),
        &config.rate_limits.public.faceit,
    );

    let faceit_avatar_routes = apply_ip_rate_limit(
        OpenApiRouter::new().routes(routes!(faceit_handler::get_public_faceit_avatar)),
        &config.rate_limits.public.faceit_avatar,
    );

    OpenApiRouter::new()
        .routes(routes!(health_handler::health_public))
        .merge(steam_routes)
        .merge(steam_avatar_routes)
        .merge(discord_routes)
        .merge(discord_avatar_routes)
        .merge(faceit_routes)
        .merge(faceit_avatar_routes)
}
