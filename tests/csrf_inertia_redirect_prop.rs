//! Feature: rust-framework-upgrade, Property 4: Inertia requests get a back
//! redirect on token mismatch.
//!
//! For any referrer page and any request carrying `X-Inertia` that fails with
//! `TokenMismatch` (cross-site POST without XSRF token), the response is a 303
//! redirect back with the flash `status` set to the page-expired message.
//!
//! **Validates: Requirements 7.1**

use app::services::messages;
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
async fn inertia_token_mismatch_redirects_back_with_page_expired_flash(app: Application) -> laravel::Result<()> {
    for page in referrers() {
        let res = app
            .post("/api/v1/file")
            .from(&page)
            .header("sec-fetch-site", "cross-site")
            .header("x-inertia", "true")
            .header("content-type", "application/json")
            .body(r#"{"id":1}"#)
            .await;
        assert_eq!(res.status(), 303, "referrer {page}, body: {}", res.text());
        res.assert_redirect_back();
        res.assert_session_has("status", messages::page_expired());
    }
    Ok(())
}
