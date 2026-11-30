use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::features::health::handler;
use crate::infra::state::AppState;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(handler::health_internal))
}
