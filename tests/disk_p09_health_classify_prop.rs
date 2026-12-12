//! Property 9: Disk_Health is classified from the probe result and probe duration.
//!
//! **Validates: Requirements 3.4, 3.5, 3.6**

use std::time::Duration;

use app::services::disk_health::{DEGRADED_THRESHOLD, HealthStatus, classify};
use proptest::prelude::*;

fn expected(probe_ok: bool, elapsed: Duration) -> HealthStatus {
    if !probe_ok {
        HealthStatus::Offline
    } else if elapsed > Duration::from_millis(2000) {
        HealthStatus::Degraded
    } else {
        HealthStatus::Online
    }
}

fn elapsed_strategy() -> impl Strategy<Value = Duration> {
    let boundary = Duration::from_millis(2000);
    prop_oneof![
        (0u64..10_000_000_000u64).prop_map(Duration::from_nanos),
        (0u64..10_000).prop_map(Duration::from_millis),
        (0u64..100_000).prop_map(Duration::from_secs),
        Just(Duration::ZERO),
        Just(boundary),
        Just(boundary - Duration::from_millis(1)),
        Just(boundary + Duration::from_millis(1)),
        Just(boundary - Duration::from_nanos(1)),
        Just(boundary + Duration::from_nanos(1)),
        Just(Duration::MAX),
    ]
}

proptest! {
    /// **Validates: Requirements 3.4, 3.5, 3.6**
    #[test]
    fn classify_follows_probe_result_and_duration(
        probe_ok in any::<bool>(),
        elapsed in elapsed_strategy(),
    ) {
        let got = classify(probe_ok, elapsed);
        prop_assert_eq!(got, expected(probe_ok, elapsed));
        if !probe_ok {
            prop_assert_eq!(got, HealthStatus::Offline);
        } else if elapsed > Duration::from_millis(2000) {
            prop_assert_eq!(got, HealthStatus::Degraded);
        } else {
            prop_assert_eq!(got, HealthStatus::Online);
        }
    }

    /// `HealthStatus` string round trip is stable.
    #[test]
    fn health_status_round_trip(probe_ok in any::<bool>(), elapsed in elapsed_strategy()) {
        let status = classify(probe_ok, elapsed);
        prop_assert_eq!(HealthStatus::parse(status.as_str()), Some(status));
    }
}

#[test]
fn threshold_boundary_is_exclusive() {
    assert_eq!(DEGRADED_THRESHOLD, Duration::from_millis(2000));
    assert_eq!(classify(true, DEGRADED_THRESHOLD), HealthStatus::Online);
    assert_eq!(
        classify(true, DEGRADED_THRESHOLD + Duration::from_nanos(1)),
        HealthStatus::Degraded
    );
}
