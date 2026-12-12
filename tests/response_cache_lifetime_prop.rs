//! Property 2: Zero lifetime disables the cache.
//!
//! **Validates: Requirements 1.5, 1.6**
//!
//! For any `RESPONSE_CACHE_LIFETIME_SECONDS`, the library `Config.lifetime`
//! that `modules::response_cache::configure` leaves after the provider
//! defaults is `Duration::ZERO` when the value is `0` (the library then skips
//! read and write) and exactly that many seconds otherwise.
use std::time::Duration;

use proptest::prelude::*;
use proptest::test_runner::{Config, TestCaseError, TestRunner};
use spatie_responsecache::Config as CacheConfig;

/// Wires the module the way `src/app.rs` does: provider first, then
/// `configure` running after the provider defaults.
fn lifetime_for(seconds: u64) -> Duration {
    let seconds = seconds.to_string();
    let app = app::testing::configure()
        .with_envs([
            ("APP_URL", "http://127.0.0.1:8000"),
            ("RESPONSE_CACHE_LIFETIME_SECONDS", seconds.as_str()),
        ])
        .create();
    app.config().section::<CacheConfig>().lifetime
}

fn lifetime_seconds() -> impl Strategy<Value = u64> {
    prop_oneof![
        3 => Just(0u64),
        7 => 1u64..=10_000_000u64,
    ]
}

#[test]
fn zero_lifetime_disables_the_cache() {
    let mut runner = TestRunner::new(Config {
        cases: 24,
        failure_persistence: None,
        ..Config::default()
    });
    runner
        .run(&lifetime_seconds(), |seconds| {
            let lifetime = lifetime_for(seconds);
            if seconds == 0 {
                prop_assert_eq!(lifetime, Duration::ZERO);
            } else {
                prop_assert_eq!(lifetime, Duration::from_secs(seconds));
            }
            Ok::<(), TestCaseError>(())
        })
        .unwrap();
}
