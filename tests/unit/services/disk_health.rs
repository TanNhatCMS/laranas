use app::services::disk_health::HealthStatus::{Degraded, Offline, Online};
use app::services::disk_health::*;
use std::time::Duration;

const ALL: [HealthStatus; 3] = [Online, Degraded, Offline];

#[test]
fn classify_offline_when_probe_fails_regardless_of_time() {
    assert_eq!(classify(false, Duration::ZERO), Offline);
    assert_eq!(classify(false, Duration::from_secs(10)), Offline);
}

#[test]
fn classify_threshold_is_strictly_greater_than_2000ms() {
    assert_eq!(classify(true, Duration::from_millis(2000)), Online);
    assert_eq!(classify(true, Duration::from_millis(2001)), Degraded);
    assert_eq!(classify(true, Duration::ZERO), Online);
}

#[test]
fn should_notify_only_on_edge_from_online() {
    for prev in ALL {
        for next in ALL {
            let expected = prev == Online && (next == Offline || next == Degraded);
            assert_eq!(should_notify(prev, next), expected, "{prev:?} -> {next:?}");
        }
    }
}

#[test]
fn status_round_trips_through_str() {
    for status in ALL {
        assert_eq!(HealthStatus::parse(status.as_str()), Some(status));
    }
    assert_eq!(HealthStatus::parse("bogus"), None);
}
