//! Property test for the dashboard disk-usage status mapping (Req 13.6).

use app::services::dashboard::{disk_status, used_percent};
use proptest::prelude::*;

fn expected(p: f64) -> &'static str {
    if p > 90.0 {
        "error"
    } else if p >= 70.0 {
        "warning"
    } else {
        "ok"
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    // Feature: laranas-drive-parity, Property 50: Disk-usage status follows the threshold mapping
    // **Validates: Requirements 13.6**
    #[test]
    fn status_follows_thresholds(p in 0.0f64..=100.0) {
        prop_assert_eq!(disk_status(p), expected(p));
    }

    // Feature: laranas-drive-parity, Property 50: Disk-usage status follows the threshold mapping
    // **Validates: Requirements 13.6**
    #[test]
    fn status_from_bytes_follows_thresholds(total in 1u64..=u64::MAX / 2, free in any::<u64>()) {
        let p = used_percent(total, free);
        prop_assert!((0.0..=100.0).contains(&p));
        prop_assert_eq!(disk_status(p), expected(p));
    }

    // Feature: laranas-drive-parity, Property 50: Disk-usage status follows the threshold mapping
    // **Validates: Requirements 13.6**
    #[test]
    fn boundaries_are_exact(delta in 0.0001f64..10.0) {
        prop_assert_eq!(disk_status(70.0 - delta), "ok");
        prop_assert_eq!(disk_status(70.0), "warning");
        prop_assert_eq!(disk_status(90.0), "warning");
        prop_assert_eq!(disk_status(90.0 + delta), "error");
    }
}
