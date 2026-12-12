//! Feature: rust-framework-upgrade, Property 6: Other 403 responses are unchanged.
//!
//! For any referrer and with or without `X-Inertia`, a 403 that is not a
//! `TokenMismatch` (a non-admin on `/api/v1/admin/*`, same-origin so CSRF passes)
//! stays a 403: no redirect and no `X-CSRF-Error` header.
//!
//! **Validates: Requirements 7.3, 7.4**

use app::models::User;
use laravel::model::create;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 50;

#[derive(Debug, Clone)]
struct Case {
    page: String,
    inertia: bool,
    target: usize,
}

fn cases() -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = ("/[a-z0-9]{1,8}(/[a-z0-9]{1,8}){0,3}", any::<bool>(), 0usize..4)
        .prop_map(|(page, inertia, target)| Case { page, inertia, target });
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

#[laravel::test]
async fn non_token_mismatch_403_is_never_redirected_or_flagged(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Test User",
        username: "thuong",
        password: "password",
    })
    .await?;

    for case in cases() {
        let mut req = match case.target {
            0 => app.post("/api/v1/admin/list-user"),
            1 => app.get("/api/v1/admin/users"),
            2 => app.get("/api/v1/admin/login-attempts"),
            _ => app.get("/api/v1/admin/redirect-rules"),
        }
        .acting_as(&user)
        .from(&case.page);
        // GET + X-Inertia without a matching asset version yields the Inertia 409, so the
        // header is only sent on the POST target.
        if case.inertia && case.target == 0 {
            req = req.header("X-Inertia", "true");
        }
        let res = if case.target == 0 {
            req.json(json!({})).await
        } else {
            req.await
        };
        assert_eq!(res.status(), 403, "{case:?}, body: {}", res.text());
        assert!(res.header("x-csrf-error").is_none(), "{case:?}");
        assert!(res.header("location").is_none(), "{case:?}: 403 must not redirect");
    }
    Ok(())
}
