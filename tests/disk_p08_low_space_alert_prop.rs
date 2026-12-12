//! Property 8: the disk-almost-full notification fires at most once every
//! 24 hours per disk. **Validates: Requirements 2.8**
use std::collections::HashMap;

use app::services::disk_usage::should_alert;
use laravel::time::Timestamp;
use proptest::prelude::*;

const DAY: i64 = 24 * 60 * 60;

fn ts(second: i64) -> Timestamp {
    Timestamp::from_second(second).unwrap()
}

/// Replays the checks (sorted by time) of several disks, recording the
/// alerts each disk would send.
fn replay(checks: &[(u8, i64)]) -> HashMap<u8, Vec<i64>> {
    let mut sorted = checks.to_vec();
    sorted.sort_by_key(|(_, t)| *t);
    let mut sent: HashMap<u8, Vec<i64>> = HashMap::new();
    for (disk, now) in sorted {
        let alerts = sent.entry(disk).or_default();
        if should_alert(alerts.last().map(|t| ts(*t)), ts(now)) {
            alerts.push(now);
        }
    }
    sent
}

proptest! {
    #[test]
    fn alerts_are_at_least_24h_apart_per_disk(
        checks in prop::collection::vec((0u8..4, 0i64..(10 * DAY)), 0..200),
    ) {
        let sent = replay(&checks);
        for alerts in sent.values() {
            for pair in alerts.windows(2) {
                prop_assert!(pair[1] - pair[0] >= DAY);
            }
            // No 24h window holds more than one alert.
            for (i, a) in alerts.iter().enumerate() {
                let in_window = alerts.iter().skip(i).take_while(|b| **b - a < DAY).count();
                prop_assert_eq!(in_window, 1);
            }
        }
    }

    #[test]
    fn alert_goes_out_when_previous_is_at_least_24h_old(
        last in 0i64..(10 * DAY),
        extra in 0i64..(10 * DAY),
    ) {
        prop_assert!(should_alert(Some(ts(last)), ts(last + DAY + extra)));
    }

    #[test]
    fn alert_is_suppressed_within_24h(last in 0i64..(10 * DAY), gap in 0i64..DAY) {
        prop_assert!(!should_alert(Some(ts(last)), ts(last + gap)));
    }

    #[test]
    fn first_alert_always_goes_out(now in 0i64..(10 * DAY)) {
        prop_assert!(should_alert(None, ts(now)));
    }

    #[test]
    fn disks_are_independent(
        a_checks in prop::collection::vec(0i64..(10 * DAY), 0..100),
        b_checks in prop::collection::vec(0i64..(10 * DAY), 0..100),
    ) {
        let only_a: Vec<(u8, i64)> = a_checks.iter().map(|t| (1, *t)).collect();
        let mut both = only_a.clone();
        both.extend(b_checks.iter().map(|t| (2u8, *t)));
        let alone = replay(&only_a);
        let together = replay(&both);
        prop_assert_eq!(alone.get(&1), together.get(&1));
    }
}
