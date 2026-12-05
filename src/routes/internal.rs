use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::features::admin_access::handler as admin_access_handler;
use crate::features::cs2_catalog::handler as cs2_handler;
use crate::features::discord::handler as discord_handler;
use crate::features::faceit::handler as faceit_handler;
use crate::features::health::handler as health_handler;
use crate::features::loadout::handler as loadout_handler;
use crate::features::modes::handler as modes_handler;
use crate::features::servers::handler as servers_handler;
use crate::features::steam::handler as steam_handler;
use crate::features::vipcore::handler as vipcore_handler;
use crate::infra::config::AppConfig;
use crate::infra::state::AppState;
use crate::web::rate_limit::apply_ip_rate_limit;

fn external_lookup_routes(config: &AppConfig) -> OpenApiRouter<AppState> {
    let basic_steam_routes = apply_ip_rate_limit(
        OpenApiRouter::new().routes(routes!(steam_handler::get_basic_steam)),
        &config.rate_limits.internal.basic_steam,
    );

    let steam_routes = apply_ip_rate_limit(
        OpenApiRouter::new().routes(routes!(steam_handler::get_internal_steam_profile)),
        &config.rate_limits.internal.steam,
    );

    let steam_avatar_routes = apply_ip_rate_limit(
        OpenApiRouter::new().routes(routes!(steam_handler::get_internal_steam_avatar)),
        &config.rate_limits.internal.steam_avatar,
    );

    let basic_discord_routes = apply_ip_rate_limit(
        OpenApiRouter::new().routes(routes!(discord_handler::get_basic_discord)),
        &config.rate_limits.internal.basic_discord,
    );

    let discord_routes = apply_ip_rate_limit(
        OpenApiRouter::new()
            .routes(routes!(discord_handler::get_discord_gateway_status))
            .routes(routes!(discord_handler::get_internal_discord_profile)),
        &config.rate_limits.internal.discord,
    );

    let discord_avatar_routes = apply_ip_rate_limit(
        OpenApiRouter::new().routes(routes!(discord_handler::get_internal_discord_avatar)),
        &config.rate_limits.internal.discord_avatar,
    );

    let basic_faceit_routes = apply_ip_rate_limit(
        OpenApiRouter::new().routes(routes!(faceit_handler::get_basic_faceit)),
        &config.rate_limits.internal.basic_faceit,
    );

    let faceit_routes = apply_ip_rate_limit(
        OpenApiRouter::new().routes(routes!(faceit_handler::get_internal_faceit_profile)),
        &config.rate_limits.internal.faceit,
    );

    let faceit_avatar_routes = apply_ip_rate_limit(
        OpenApiRouter::new().routes(routes!(faceit_handler::get_internal_faceit_avatar)),
        &config.rate_limits.internal.faceit_avatar,
    );

    OpenApiRouter::new()
        .merge(basic_steam_routes)
        .merge(steam_routes)
        .merge(steam_avatar_routes)
        .merge(basic_discord_routes)
        .merge(discord_routes)
        .merge(discord_avatar_routes)
        .merge(basic_faceit_routes)
        .merge(faceit_routes)
        .merge(faceit_avatar_routes)
}

pub fn router(config: &AppConfig) -> OpenApiRouter<AppState> {
    let cs2_catalog_routes = apply_ip_rate_limit(
        OpenApiRouter::new()
            .routes(routes!(cs2_handler::get_cs2_status))
            .routes(routes!(cs2_handler::get_cs2_languages))
            .routes(routes!(cs2_handler::sync_cs2_languages))
            .routes(routes!(cs2_handler::purge_cs2_cache))
            .routes(routes!(cs2_handler::get_cs2_item_by_id))
            .routes(routes!(cs2_handler::get_cs2_skins))
            .routes(routes!(cs2_handler::get_cs2_skins_not_grouped))
            .routes(routes!(cs2_handler::get_cs2_stickers))
            .routes(routes!(cs2_handler::get_cs2_sticker_slabs))
            .routes(routes!(cs2_handler::get_cs2_keychains))
            .routes(routes!(cs2_handler::get_cs2_collections))
            .routes(routes!(cs2_handler::get_cs2_crates))
            .routes(routes!(cs2_handler::get_cs2_keys))
            .routes(routes!(cs2_handler::get_cs2_collectibles))
            .routes(routes!(cs2_handler::get_cs2_agents))
            .routes(routes!(cs2_handler::get_cs2_patches))
            .routes(routes!(cs2_handler::get_cs2_graffiti))
            .routes(routes!(cs2_handler::get_cs2_music_kits))
            .routes(routes!(cs2_handler::get_cs2_base_weapons))
            .routes(routes!(cs2_handler::get_cs2_highlights))
            .routes(routes!(cs2_handler::get_cs2_pets))
            .routes(routes!(cs2_handler::get_cs2_inventory))
            .routes(routes!(cs2_handler::get_cs2_category)),
        &config.rate_limits.internal.cs2_catalog,
    );

    let vipcore_routes = apply_ip_rate_limit(
        OpenApiRouter::new()
            .routes(routes!(vipcore_handler::get_internal_vipcore_models))
            .routes(routes!(vipcore_handler::get_internal_vipcore_mvps))
            .routes(routes!(vipcore_handler::get_internal_vipcore_weapons))
            .routes(routes!(vipcore_handler::purge_vipcore_cache)),
        &config.rate_limits.internal.vipcore,
    );

    let modes_routes = apply_ip_rate_limit(
        OpenApiRouter::new()
            .routes(routes!(modes_handler::list_modes))
            .routes(routes!(modes_handler::get_mode_by_id))
            .routes(routes!(modes_handler::create_mode))
            .routes(routes!(modes_handler::update_mode))
            .routes(routes!(modes_handler::delete_mode)),
        &config.rate_limits.internal.modes,
    );

    let servers_routes = apply_ip_rate_limit(
        OpenApiRouter::new()
            .routes(routes!(servers_handler::list_servers))
            .routes(routes!(servers_handler::list_servers_by_group))
            .routes(routes!(servers_handler::get_server_by_id))
            .routes(routes!(servers_handler::create_server))
            .routes(routes!(servers_handler::update_server))
            .routes(routes!(servers_handler::delete_server))
            .routes(routes!(servers_handler::toggle_server_maintenance))
            .routes(routes!(servers_handler::execute_server_rcon)),
        &config.rate_limits.internal.servers,
    );

    let admin_access_routes = apply_ip_rate_limit(
        OpenApiRouter::new()
            .routes(routes!(admin_access_handler::list_admins))
            .routes(routes!(admin_access_handler::create_admin))
            .routes(routes!(admin_access_handler::get_admin))
            .routes(routes!(admin_access_handler::update_admin))
            .routes(routes!(admin_access_handler::revoke_admin))
            .routes(routes!(admin_access_handler::get_effective_access))
            .routes(routes!(admin_access_handler::list_admin_groups))
            .routes(routes!(admin_access_handler::create_admin_group))
            .routes(routes!(admin_access_handler::get_admin_group))
            .routes(routes!(admin_access_handler::update_admin_group))
            .routes(routes!(admin_access_handler::delete_admin_group)),
        &config.rate_limits.internal.admin_access,
    );

    OpenApiRouter::new()
        .routes(routes!(health_handler::health_internal))
        .merge(external_lookup_routes(config))
        .merge(cs2_catalog_routes)
        .merge(vipcore_routes)
        .merge(modes_routes)
        .merge(servers_routes)
        .merge(admin_access_routes)
        .merge(loadout_routes(config))
}

fn loadout_routes(config: &AppConfig) -> OpenApiRouter<AppState> {
    let loadout_read_routes = apply_ip_rate_limit(
        OpenApiRouter::new()
            .routes(routes!(loadout_handler::get_internal_weapons))
            .routes(routes!(loadout_handler::get_internal_knives))
            .routes(routes!(loadout_handler::get_internal_gloves))
            .routes(routes!(loadout_handler::get_internal_agents))
            .routes(routes!(loadout_handler::get_internal_agent_patches))
            .routes(routes!(loadout_handler::get_internal_music_kit))
            .routes(routes!(loadout_handler::get_internal_pin))
            .routes(routes!(loadout_handler::get_internal_graffiti)),
        &config.rate_limits.internal.loadout_read,
    );

    let loadout_write_routes = apply_ip_rate_limit(
        OpenApiRouter::new()
            .routes(routes!(loadout_handler::put_internal_weapon))
            .routes(routes!(loadout_handler::delete_internal_weapon))
            .routes(routes!(
                loadout_handler::post_internal_weapon_stattrak_reset
            ))
            .routes(routes!(loadout_handler::put_internal_knife))
            .routes(routes!(loadout_handler::delete_internal_knife))
            .routes(routes!(loadout_handler::post_internal_knife_stattrak_reset))
            .routes(routes!(loadout_handler::put_internal_glove))
            .routes(routes!(loadout_handler::delete_internal_glove))
            .routes(routes!(loadout_handler::put_internal_agent))
            .routes(routes!(loadout_handler::delete_internal_agent))
            .routes(routes!(loadout_handler::put_internal_agent_patch))
            .routes(routes!(loadout_handler::delete_internal_agent_patch))
            .routes(routes!(loadout_handler::put_internal_music_kit))
            .routes(routes!(loadout_handler::delete_internal_music_kit))
            .routes(routes!(loadout_handler::put_internal_pin))
            .routes(routes!(loadout_handler::delete_internal_pin))
            .routes(routes!(loadout_handler::put_internal_graffiti))
            .routes(routes!(loadout_handler::delete_internal_graffiti)),
        &config.rate_limits.internal.loadout_write,
    );

    OpenApiRouter::new()
        .merge(loadout_read_routes)
        .merge(loadout_write_routes)
}
