//! Property 25: failure notifications are sent only for a failure outside a throttle window.
//!
//! **Validates: Requirements 5.14, 5.17**

use app::modules::health::should_notify;
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
enum Status {
    Passed,
    Warning,
    Failed,
    Crashed,
}

impl Status {
    fn is_failure(self) -> bool {
        matches!(self, Status::Failed | Status::Crashed)
    }
}

fn status() -> impl Strategy<Value = Status> {
    prop_oneof![
        Just(Status::Passed),
        Just(Status::Warning),
        Just(Status::Failed),
        Just(Status::Crashed),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn single_decision_matches_rule(
        any_failed in any::<bool>(),
        last in proptest::option::of(0u64..2_000_000_000),
        now in 0u64..2_000_000_000,
        throttle in prop_oneof![Just(0u64), 0u64..10_000],
    ) {
        // A throttle of 0 means no window, even if `last` is in the future.
        let window_active = throttle > 0 && last.is_some_and(|sent| now < sent + throttle * 60);
        prop_assert_eq!(should_notify(any_failed, last, now, throttle), any_failed && !window_active);
    }

    #[test]
    fn run_sequences_notify_only_for_failures_outside_window(
        runs in proptest::collection::vec((proptest::collection::vec(status(), 0..6), 0u64..7_200), 1..30),
        start in 0u64..1_000_000_000,
        throttle in prop_oneof![Just(0u64), 0u64..120],
    ) {
        let mut now = start;
        let mut last_sent: Option<u64> = None;
        for (statuses, step) in runs {
            now += step;
            let any_failed = statuses.iter().any(|s| s.is_failure());
            let window_active = last_sent.is_some_and(|sent| now < sent + throttle * 60);
            let notify = should_notify(any_failed, last_sent, now, throttle);

            prop_assert_eq!(notify, any_failed && !window_active);
            if !any_failed {
                prop_assert!(!notify, "passing/warning-only runs never notify");
            }
            if throttle == 0 {
                prop_assert_eq!(notify, any_failed, "zero throttle means no window");
            }
            if notify {
                last_sent = Some(now);
            }
        }
    }
}
