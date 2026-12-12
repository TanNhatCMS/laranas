//! Property 7: storage warning level is classified by percentage thresholds.
//!
//! **Validates: Requirements 2.6, 2.7**

use app::services::disk_usage::{UsageLevel, classify};
use proptest::prelude::*;

/// Independent reference in u128: red <=> free*100 < 5*total,
/// yellow <=> 5% <= free < 10%, otherwise ok.
fn reference(total: u64, free: u64) -> UsageLevel {
    let (t, f) = (u128::from(total), u128::from(free));
    if f * 100 < 5 * t {
        UsageLevel::Red
    } else if f * 100 < 10 * t {
        UsageLevel::Yellow
    } else {
        UsageLevel::Ok
    }
}

fn total_and_free() -> impl Strategy<Value = (u64, u64)> {
    prop_oneof![
        (1..=u64::MAX).prop_flat_map(|t| (Just(t), 0..=t)),
        (1..=10_000u64).prop_flat_map(|t| (Just(t), 0..=t)),
        // Free values clustered around the 5% and 10% boundaries.
        (1..=u64::MAX, prop::sample::select(vec![5u128, 10]), -2i128..=2).prop_map(|(t, pct, delta)| {
            let base = (u128::from(t) * pct / 100) as i128 + delta;
            (t, base.clamp(0, i128::from(t)) as u64)
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn classify_matches_percentage_thresholds((total, free) in total_and_free()) {
        prop_assert_eq!(classify(total, free), reference(total, free));
    }
}

#[test]
fn exact_boundaries_and_neighbours() {
    for total in [1u64, 2, 19, 20, 99, 100, 101, 1000, u64::MAX - 1, u64::MAX] {
        let t = u128::from(total);
        for pct in [5u128, 10] {
            // Smallest free with free*100 >= pct*total, and its neighbours.
            let edge = (pct * t).div_ceil(100) as u64;
            for free in [edge.saturating_sub(1), edge, edge.saturating_add(1)] {
                let free = free.min(total);
                assert_eq!(classify(total, free), reference(total, free), "{total}/{free}");
            }
        }
        assert_eq!(classify(total, 0), reference(total, 0));
        assert_eq!(classify(total, total), UsageLevel::Ok);
    }
    assert_eq!(classify(100, 4), UsageLevel::Red);
    assert_eq!(classify(100, 5), UsageLevel::Yellow);
    assert_eq!(classify(100, 9), UsageLevel::Yellow);
    assert_eq!(classify(100, 10), UsageLevel::Ok);
}

#[test]
fn unknown_total_is_ok() {
    assert_eq!(classify(0, 0), UsageLevel::Ok);
    assert_eq!(classify(0, 5), UsageLevel::Ok);
}
