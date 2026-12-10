//! Property 8: every successful login response keeps the token-pair envelope shape
//! (Requirement 3.18).
//!
//! Cases are drawn up front with a proptest `TestRunner` and looped inside one
//! rolled-back transaction (see `tests/support/mod.rs`).

use app::models::User;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use serde_json::Value;

const CASES: u32 = 25;

fn cases() -> Vec<(String, String)> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = ("[a-z][a-z0-9_]{2,12}", "[A-Za-z0-9!#%*+=?_-]{8,32}");
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

// Feature: spatie-rust-libs-integration, Property 8: Every successful login response keeps the token-pair envelope shape
// **Validates: Requirements 3.18**
#[laravel::test]
async fn successful_login_keeps_token_pair_envelope(app: Application) -> laravel::Result<()> {
    for (index, (name, password)) in cases().into_iter().enumerate() {
        let username = format!("{name}{index}");
        User::factory()
            .with_password(password.clone())
            .state({
                let username = username.clone();
                move |user, _| user.username(username.as_str())
            })
            .create()
            .await?;

        let res = app
            .post("/api/v1/auth/login")
            .json(json!({ "username": username, "password": password }))
            .await;
        res.assert_ok();
        let body = res.json();

        assert_eq!(body["success"], Value::Bool(true), "case {index}: {body}");
        // respondWithTokenPair keeps the tokens at the top level, next to `data.user`.
        let data = &body;
        assert_eq!(body["data"]["user"]["username"], json!(username), "case {index}");
        for key in ["access_token", "refresh_token"] {
            let token = data[key].as_str().unwrap_or_default();
            assert!(!token.is_empty(), "case {index}: {key} missing in {body}");
            assert_eq!(token.split('.').count(), 3, "case {index}: {key} is not a JWT");
        }
        assert_eq!(data["token_type"], json!("bearer"), "case {index}");
        assert_eq!(data["expires_in"], json!(86400), "case {index}");
    }
    Ok(())
}
