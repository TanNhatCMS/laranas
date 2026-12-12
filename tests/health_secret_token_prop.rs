//! Property 11: `GET /health/json` requires an exact, nonblank secret token
//! (Requirements 5.8, 5.9, 5.10, 11.9; F14, F18).
//!
//! Routes are not mounted globally yet, so the test app mounts
//! `modules::health::routes::public` with the health provider and `configure`.
//! One application is built per generated configured token (drawn up front
//! with a proptest `TestRunner`); several header values are tried against it.

use laravel::Application;
use laravel::testing::MakesHttpRequests;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 24;

#[derive(Debug, Clone)]
struct Case {
    /// Configured `HEALTH_SECRET_TOKEN` (may be blank or whitespace only).
    configured: String,
    /// Other header values to try besides the configured token itself.
    others: Vec<String>,
}

fn token() -> impl Strategy<Value = String> {
    "[A-Za-z0-9_-]{1,32}"
}

fn case() -> impl Strategy<Value = Case> {
    let configured = prop_oneof![
        3 => token(),
        1 => Just(String::new()),
        1 => Just("   ".to_string()),
    ];
    (configured, prop::collection::vec(token(), 0..4), token()).prop_map(|(configured, mut others, extra)| {
        // Near misses of the configured token: case change, prefix, suffix, truncation.
        others.push(configured.to_uppercase());
        others.push(configured.to_lowercase());
        others.push(format!("{configured}{extra}"));
        others.push(format!("{extra}{configured}"));
        if configured.len() > 1 {
            others.push(configured[..configured.len() - 1].to_string());
        }
        others.push(extra);
        others.push(String::new());
        Case { configured, others }
    })
}

fn cases() -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = case();
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application(token: &str) -> Application {
    app::testing::configure()
        .with_envs([("HEALTH_SECRET_TOKEN", token)])
        .create()
}

/// A 403 from `/health/json` carries no check detail.
fn assert_forbidden(res: &laravel::testing::TestResponse, ctx: &str) {
    res.assert_status(403);
    let body = res.text();
    assert!(
        !body.contains("checkResults") && !body.contains("finishedAt") && !body.contains("healthy"),
        "{ctx}: 403 leaked check detail: {body}"
    );
}

// Feature: spatie-rust-libs-integration, Property 11: GET /health/json requires an exact, nonblank secret token
// **Validates: Requirements 5.8, 5.9, 5.10, 11.9**
#[tokio::test]
async fn json_health_requires_exact_nonblank_token() {
    for (index, case) in cases().into_iter().enumerate() {
        let app = application(&case.configured);
        let nonblank = !case.configured.trim().is_empty();
        let ctx = format!("case {index}: {case:?}");

        // No header: always 403.
        assert_forbidden(&app.get("/health/json").await, &ctx);

        // Configured token as header: allowed only when nonblank.
        let res = app.get("/health/json").header("X-Secret-Token", &case.configured).await;
        if nonblank {
            assert_ne!(res.text(), r#"{"error":"Forbidden"}"#, "{ctx}: exact token rejected");
        } else if case.configured.is_empty() {
            // An empty header value is still never accepted for a blank token.
            assert_forbidden(&res, &ctx);
        } else {
            assert_forbidden(&res, &ctx);
        }

        // Any other value: 403 (a blank configured token never matches anything).
        for other in case.others.iter().filter(|other| **other != case.configured) {
            let res = app.get("/health/json").header("X-Secret-Token", other).await;
            assert_forbidden(&res, &format!("{ctx}, header {other:?}"));
        }
    }
}
