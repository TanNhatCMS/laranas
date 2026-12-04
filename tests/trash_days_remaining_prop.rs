//! Property test: days-remaining is consistent with the purge window
//! (Requirement 9.6). Pure logic, no database.

use app::services::drive_views::days_remaining;
use app::services::trash_purge::{TRASH_RETENTION_DAYS, is_expired};
use laravel::time::Timestamp;
use proptest::prelude::*;

const DAY: i64 = 86_400;
const BASE: i64 = 1_700_000_000;

fn ts(sec: i64) -> Timestamp {
    Timestamp::from_second(sec).expect("valid timestamp")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    // Feature: laranas-drive-parity, Property 26: Days-remaining is computed consistently with the purge window
    /// **Validates: Requirements 9.6**
    #[test]
    fn days_remaining_matches_purge_window(
        deleted_at in BASE..BASE + 100 * DAY,
        // age in seconds, covering future-dated (negative), inside, boundary and past window
        age in -2 * DAY..70 * DAY,
        boundary in prop::sample::select(vec![-1i64, 0, 1]),
        use_boundary in any::<bool>(),
    ) {
        let window = TRASH_RETENTION_DAYS * DAY;
        let age = if use_boundary { window + boundary } else { age };
        let now = deleted_at + age;
        let dr = days_remaining(ts(deleted_at), ts(now));

        // Always within 0..=retention days.
        prop_assert!((0..=TRASH_RETENTION_DAYS).contains(&dr));

        // Expected value: ceil of the time left, clamped at zero.
        let left = (window - age).clamp(0, window);
        prop_assert_eq!(dr, (left + DAY - 1) / DAY);

        // Consistency with the purger: expired items show 0, and a positive
        // count means the item is not yet purgeable.
        let expired = is_expired(ts(deleted_at), ts(now));
        if expired {
            prop_assert_eq!(dr, 0);
        }
        if dr > 0 {
            prop_assert!(!expired);
        }
        // Past the window by any amount: expired and zero; before it: positive.
        prop_assert_eq!(expired, age > window);
        prop_assert_eq!(dr == 0, age >= window);
    }

    // Feature: laranas-drive-parity, Property 26: Days-remaining is computed consistently with the purge window
    /// **Validates: Requirements 9.6**
    #[test]
    fn days_remaining_never_increases_over_time(
        deleted_at in BASE..BASE + 100 * DAY,
        t1 in 0i64..70 * DAY,
        step in 0i64..10 * DAY,
    ) {
        let a = days_remaining(ts(deleted_at), ts(deleted_at + t1));
        let b = days_remaining(ts(deleted_at), ts(deleted_at + t1 + step));
        prop_assert!(b <= a);
    }
}
