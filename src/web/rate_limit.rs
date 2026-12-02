use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use axum::response::IntoResponse;
use tower_governor::GovernorLayer;
use tower_governor::errors::GovernorError;
use tower_governor::governor::GovernorConfigBuilder;
use tower_governor::key_extractor::{KeyExtractor, PeerIpKeyExtractor, SmartIpKeyExtractor};
use utoipa_axum::router::OpenApiRouter;

use crate::infra::rate_limit_config::RateLimitPolicy;
use crate::web::error::AppError;

#[derive(Clone, Copy, Debug)]
pub struct FallbackIpKeyExtractor;

impl KeyExtractor for FallbackIpKeyExtractor {
    type Key = IpAddr;

    fn extract<T>(&self, req: &axum::http::Request<T>) -> Result<Self::Key, GovernorError> {
        if let Ok(ip) = SmartIpKeyExtractor.extract(req) {
            return Ok(ip);
        }
        if let Ok(ip) = PeerIpKeyExtractor.extract(req) {
            return Ok(ip);
        }
        Ok(IpAddr::V4(Ipv4Addr::LOCALHOST))
    }
}

pub fn apply_ip_rate_limit<S: Clone + Send + Sync + 'static>(
    router: OpenApiRouter<S>,
    policy: &RateLimitPolicy,
) -> OpenApiRouter<S> {
    if !policy.enabled {
        return router;
    }

    let millis = 1000_u64
        .checked_div(policy.per_second)
        .map_or(1000, |v| v.max(1));
    let burst = policy.burst_size.max(1);

    let conf = GovernorConfigBuilder::default()
        .key_extractor(FallbackIpKeyExtractor)
        .period(Duration::from_millis(millis))
        .burst_size(burst)
        .finish()
        .expect("invalid governor rate limit configuration");

    let limiter = conf.limiter().clone();
    if tokio::runtime::Handle::try_current().is_ok() {
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(60));
            loop {
                interval.tick().await;
                limiter.retain_recent();
            }
        });
    }

    let layer = GovernorLayer::new(conf).error_handler(|_err| {
        AppError::TooManyRequests(String::from("Too many requests")).into_response()
    });

    router.layer(layer)
}
