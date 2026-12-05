use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::features::admin_access::handler as admin_access_handler;
use crate::features::faceit::handler as faceit_handler;
use crate::features::health::handler;
use crate::features::loadout::handler as loadout_handler;
use crate::features::player_sync::handler as player_sync_handler;
use crate::features::punishments::handler as punishments_handler;
use crate::features::servers::handler as servers_handler;
use crate::features::vipcore::handler as vipcore_handler;
use crate::infra::state::AppState;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(handler::health_server))
        .routes(routes!(faceit_handler::get_server_faceit_player))
        .routes(routes!(faceit_handler::post_server_faceit_batch_lookup))
        .routes(routes!(punishments_handler::sync_punishments))
        .routes(routes!(punishments_handler::check_player_punishments))
        .routes(routes!(punishments_handler::check_ip_punishments))
        .routes(routes!(punishments_handler::create_punishment))
        .routes(routes!(punishments_handler::revoke_punishment))
        .routes(routes!(servers_handler::list_server_servers))
        .routes(routes!(admin_access_handler::sync_server_admins))
        .routes(routes!(admin_access_handler::get_server_admin_groups))
        .routes(routes!(admin_access_handler::check_server_admin))
        .routes(routes!(vipcore_handler::get_server_vipcore_models_catalog))
        .routes(routes!(vipcore_handler::get_server_vipcore_player_models))
        .routes(routes!(player_sync_handler::get_server_player))
        .routes(routes!(player_sync_handler::get_server_player_avatar))
        .routes(routes!(loadout_handler::get_server_weapons))
        .routes(routes!(loadout_handler::get_server_knives))
        .routes(routes!(loadout_handler::get_server_gloves))
        .routes(routes!(loadout_handler::get_server_agents))
        .routes(routes!(loadout_handler::get_server_music_kit))
        .routes(routes!(loadout_handler::get_server_pin))
        .routes(routes!(loadout_handler::get_server_graffiti))
        .routes(routes!(loadout_handler::post_server_stattrak))
}
