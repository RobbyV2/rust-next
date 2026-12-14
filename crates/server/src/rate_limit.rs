//! Per-client-IP rate limiting for `/api/*` using GCRA (the algorithm behind `governor`).

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::num::{NonZeroU32, NonZeroU64};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::{
    Json,
    extract::{ConnectInfo, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use rust_next_api::ErrorResponse;

use crate::client_ip::TrustedProxies;

/// Smallest key count at which stale buckets are swept.
const MIN_SWEEP: usize = 1024;

/// Generic cell rate algorithm keyed by client IP.
///
/// Each client costs one `Instant` (its theoretical arrival time). A bucket whose arrival time
/// is in the past is indistinguishable from a fresh one, so those are swept whenever the map
/// doubles in size: memory stays proportional to clients seen within one burst window, no
/// matter how many distinct addresses show up over the server's lifetime.
#[derive(Debug)]
pub struct RateLimiter {
    /// Time to replenish one request.
    interval: Duration,
    /// How far ahead of now a client may run: `interval * (burst - 1)`.
    tolerance: Duration,
    trusted_proxies: TrustedProxies,
    buckets: Mutex<Buckets>,
}

#[derive(Debug)]
struct Buckets {
    arrival: HashMap<IpAddr, Instant>,
    sweep_at: usize,
}

impl RateLimiter {
    /// `per_second` requests per second per client, with bursts of up to `burst` requests.
    pub fn new(per_second: NonZeroU64, burst: NonZeroU32, trusted_proxies: TrustedProxies) -> Self {
        let interval = Duration::from_nanos((1_000_000_000 / per_second).max(1));
        Self {
            interval,
            tolerance: interval * (burst.get() - 1),
            trusted_proxies,
            buckets: Mutex::new(Buckets {
                arrival: HashMap::new(),
                sweep_at: MIN_SWEEP,
            }),
        }
    }

    /// Admits a request from `client` at `now`, or returns how long it must wait.
    pub fn check(&self, client: IpAddr, now: Instant) -> Result<(), Duration> {
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        let arrival = buckets.arrival.get(&client).map_or(now, |&at| at.max(now));
        let ahead = arrival - now;
        if ahead > self.tolerance {
            return Err(ahead - self.tolerance);
        }
        buckets.arrival.insert(client, arrival + self.interval);

        if buckets.arrival.len() >= buckets.sweep_at {
            buckets.arrival.retain(|_, at| *at > now);
            buckets.sweep_at = (buckets.arrival.len() * 2).max(MIN_SWEEP);
        }
        Ok(())
    }

    #[cfg(test)]
    fn tracked_clients(&self) -> usize {
        self.buckets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .arrival
            .len()
    }
}

/// Axum middleware: `429 Too Many Requests` with `Retry-After` once a client exceeds its quota.
pub async fn limit(State(limiter): State<Arc<RateLimiter>>, req: Request, next: Next) -> Response {
    let Some(ConnectInfo(peer)) = req.extensions().get::<ConnectInfo<SocketAddr>>().copied() else {
        // Only reachable if the server is not started with `into_make_service_with_connect_info`.
        tracing::error!("rate limiter: missing ConnectInfo<SocketAddr>");
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let client = limiter
        .trusted_proxies
        .resolve_client_ip(peer.ip(), req.headers());

    match limiter.check(client, Instant::now()) {
        Ok(()) => next.run(req).await,
        Err(wait) => {
            let secs = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
            let mut res = (
                StatusCode::TOO_MANY_REQUESTS,
                Json(ErrorResponse {
                    error: format!("Too many requests, retry after {secs}s"),
                }),
            )
                .into_response();
            res.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(secs));
            res
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    fn limiter(per_second: u64, burst: u32) -> RateLimiter {
        RateLimiter::new(
            NonZeroU64::new(per_second).expect("nonzero"),
            NonZeroU32::new(burst).expect("nonzero"),
            TrustedProxies::None,
        )
    }

    fn ip(n: u32) -> IpAddr {
        IpAddr::V4(Ipv4Addr::from(n))
    }

    #[test]
    fn admits_a_burst_then_replenishes_at_the_configured_rate() {
        let limiter = limiter(2, 3);
        let t0 = Instant::now();
        for _ in 0..3 {
            assert_eq!(limiter.check(ip(1), t0), Ok(()));
        }
        let wait = limiter.check(ip(1), t0).expect_err("burst exhausted");
        assert_eq!(wait, Duration::from_millis(500));

        // Other clients have their own budget.
        assert_eq!(limiter.check(ip(2), t0), Ok(()));

        // One token every 500ms.
        assert!(
            limiter
                .check(ip(1), t0 + Duration::from_millis(499))
                .is_err()
        );
        assert_eq!(
            limiter.check(ip(1), t0 + Duration::from_millis(500)),
            Ok(())
        );
        assert!(
            limiter
                .check(ip(1), t0 + Duration::from_millis(500))
                .is_err()
        );

        // A long pause refills the whole burst, never more.
        let later = t0 + Duration::from_secs(60);
        for _ in 0..3 {
            assert_eq!(limiter.check(ip(1), later), Ok(()));
        }
        assert!(limiter.check(ip(1), later).is_err());
    }

    #[test]
    fn memory_stays_bounded_under_address_rotation() {
        let limiter = limiter(1, 1);
        let t0 = Instant::now();
        for n in 0..100_000 {
            // Each client is idle again two seconds after its single request.
            let now = t0 + Duration::from_millis(u64::from(n));
            assert_eq!(limiter.check(ip(n), now), Ok(()));
        }
        assert!(
            limiter.tracked_clients() < 4 * MIN_SWEEP,
            "tracked {} clients",
            limiter.tracked_clients()
        );
    }
}
