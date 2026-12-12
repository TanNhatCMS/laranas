//! Feature: rust-framework-upgrade, Property 5: Non-Inertia token mismatch
//! keeps the Framework default.
//!
//! For any request without `X-Inertia` that fails with `TokenMismatch`
//! (cross-site POST without XSRF token), the response is the Framework
//! default: 403 with `X-CSRF-Error: token-mismatch`, no redirect, no flash.
//!
//! **Validates: Requirements 7.2**

use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 50;

fn referrers() -> Vec<String> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = "/[a-z0-9]{1,8}(/[a-z0-9]{1,8}){0,3}";
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

#[laravel::test]
async fn non_inertia_token_mismatch_keeps_framework_default(app: Application) -> laravel::Result<()> {
    for page in referrers() {
        let res = app
            .post("/api/v1/file")
            .from(&page)
            .header("sec-fetch-site", "cross-site")
            .header("content-type", "application/json")
            .body(r#"{"id":1}"#)
            .await;
        assert_eq!(res.status(), 403, "referrer {page}, body: {}", res.text());
        assert_eq!(
            res.header("x-csrf-error").unwrap_or_default(),
            "token-mismatch",
            "referrer {page}: missing X-CSRF-Error header"
        );
        assert!(res.header("location").is_none(), "referrer {page}: unexpected redirect");
        res.assert_session_missing("status");
    }
    Ok(())
}
