//! Property test: uploads that would exceed the quota are rejected before any
//! write (Req 8.3).
//!
//! - `would_exceed` (pure decision) is checked against an `i128` reference.
//! - `QuotaService::check_upload` is checked against a booted application on
//!   SQLite (`DB_CONNECTION=sqlite`, see `sqlite_app`). The test seeds
//!   `user_quotas`, calls `check_upload` and asserts that it reports the
//!   rejection exactly when the reference says so, and that `files`,
//!   `file_versions` and `user_quotas` are unchanged afterwards.
//!
//! The integration test is `#[ignore]`d by default because the app boots with
//! the Postgres default connection; the pure-logic test always runs. Run both
//! on SQLite with the command in the `#[ignore]` reason.

use app::services::quota::{QuotaService, would_exceed};
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

fn reference(used: i64, quota: i64, incoming: i64) -> bool {
    i128::from(used) + i128::from(incoming.max(0)) > i128::from(quota)
}

/// Values near the quota boundary plus arbitrary values.
fn amounts() -> impl Strategy<Value = (i64, i64, i64)> {
    prop_oneof![
        // arbitrary non-negative
        (0i64..=i64::MAX, 0i64..=i64::MAX, 0i64..=i64::MAX),
        // small values, boundary-dense
        (0i64..2_000, 0i64..2_000, 0i64..2_000),
        // incoming chosen around the remaining room
        (0i64..1_000_000, 0i64..1_000_000, -3i64..=3).prop_map(|(used, extra, d)| {
            let quota = used + extra;
            (used, quota, (extra + d).max(0))
        }),
        // negative incoming is treated as 0
        (0i64..1_000, 0i64..1_000, i64::MIN..0),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: CASES, failure_persistence: None, ..ProptestConfig::default() })]

    // Feature: laranas-drive-parity, Property 18: Uploads that would exceed quota are rejected before any write
    /// **Validates: Requirements 8.3**
    #[test]
    fn would_exceed_matches_reference((used, quota, incoming) in amounts()) {
        prop_assert_eq!(would_exceed(used, quota, incoming), reference(used, quota, incoming));
        // Exactly at the limit is accepted, one byte more is rejected.
        if used <= quota {
            prop_assert!(!would_exceed(used, quota, quota - used));
            if quota < i64::MAX {
                prop_assert!(would_exceed(used, quota, quota - used + 1));
            }
        }
    }
}

async fn count_files() -> i64 {
    db::query!("SELECT COUNT(*) FROM files")
        .scalar::<i64>()
        .await
        .expect("count")
        .unwrap_or(0)
}

async fn count_versions() -> i64 {
    db::query!("SELECT COUNT(*) FROM file_versions")
        .scalar::<i64>()
        .await
        .expect("count")
        .unwrap_or(0)
}

// Feature: laranas-drive-parity, Property 18: Uploads that would exceed quota are rejected before any write
/// **Validates: Requirements 8.3**
#[ignore = "needs a database: run with DB_CONNECTION=primary DATABASE_URL=sqlite://<abs-path>/q.sqlite?mode=rwc&journal_mode=memory&synchronous=off JWT_SECRET=<32+ chars> cargo test --test quota_rejection_prop -- --include-ignored"]
#[laravel::test]
async fn check_upload_rejects_without_writing(_app: laravel::Application) -> laravel::Result<()> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = amounts();
    for case in 0..CASES {
        let (used, quota, incoming) = strategy.new_tree(&mut runner).expect("generate").current();
        let user_id = i64::from(case) + 1;
        let username = format!("u{user_id}");
        db::query!(
            "INSERT INTO users (id, name, username, password, created_at, updated_at) \
             VALUES ({user_id}, 'u', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
        )
        .insert()
        .await?;
        db::query!(
            "INSERT INTO user_quotas (user_id, quota_bytes, used_bytes, updated_at) \
             VALUES ({user_id}, {quota}, {used}, CURRENT_TIMESTAMP)"
        )
        .insert()
        .await?;

        let before = (count_files().await, count_versions().await);
        let result = QuotaService::check_upload(user_id, incoming).await?;
        let after = (count_files().await, count_versions().await);

        let expect_reject = reference(used, quota, incoming);
        assert_eq!(
            result.is_some(),
            expect_reject,
            "case {case}: used={used} quota={quota} incoming={incoming}"
        );
        if let Some(exceeded) = result {
            assert_eq!((exceeded.used_bytes, exceeded.quota_bytes), (used, quota));
        }
        assert_eq!(before, after, "case {case}: check_upload must not write files/versions");

        let stored = db::query!("SELECT used_bytes FROM user_quotas WHERE user_id = {user_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(-1);
        assert_eq!(
            stored, used,
            "case {case}: used_bytes must be unchanged by check_upload"
        );
    }
    Ok(())
}
