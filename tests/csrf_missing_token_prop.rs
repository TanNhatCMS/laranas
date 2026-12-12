//! Property 1: a cross-site state-changing request to a CSRF-protected
//! `/api/v1` route with no Bearer token and no valid `X-XSRF-TOKEN` is
//! rejected with 403 and `X-CSRF-Error: token-mismatch`.
//!
//! **Validates: Requirements 6.1, 6.2**
//!
//! The cases are drawn outside the test body and replayed inside the single
//! `#[laravel::test]` transaction. The test client sends `sec-fetch-site:
//! same-origin` by default, so each request overrides it with `cross-site`.

use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 48;

#[derive(Debug, Clone)]
struct Case {
    method: &'static str,
    path: &'static str,
    content_type: &'static str,
    body: String,
    /// `None` = no header; `Some` = a header value that is not a valid token.
    bad_token: Option<String>,
    accept: Option<&'static str>,
}

fn case() -> impl Strategy<Value = Case> {
    let route = prop_oneof![
        Just(("POST", "/api/v1/file")),
        Just(("POST", "/api/v1/folders/create")),
        Just(("POST", "/api/v1/folders/delete")),
        Just(("POST", "/api/v1/file/update")),
        Just(("POST", "/api/v1/stars/set")),
        Just(("POST", "/api/v1/comments/create")),
        Just(("POST", "/api/v1/share-links/create")),
        Just(("POST", "/api/v1/upload/init")),
        Just(("PUT", "/api/v1/upload/part")),
        Just(("POST", "/api/v1/auth/logout")),
        Just(("POST", "/api/v1/admin/disks/create")),
        Just(("POST", "/api/v1/admin/users/set-role")),
    ];
    (
        route,
        prop_oneof![
            Just("application/json"),
            Just("text/plain"),
            Just("application/x-www-form-urlencoded")
        ],
        "[a-z0-9]{0,12}",
        prop::option::of("[A-Za-z0-9%=_-]{0,40}"),
        prop_oneof![
            Just(None),
            Just(Some("application/json")),
            Just(Some("*/*")),
            Just(Some("text/html"))
        ],
    )
        .prop_map(|((method, path), content_type, text, bad_token, accept)| Case {
            method,
            path,
            content_type,
            body: if content_type == "application/json" {
                format!(r#"{{"id":1,"name":"{text}"}}"#)
            } else {
                text
            },
            bad_token,
            accept,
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

#[laravel::test]
async fn missing_csrf_token_is_rejected_with_token_mismatch(app: Application) -> laravel::Result<()> {
    for (index, case) in cases().into_iter().enumerate() {
        let mut request = match case.method {
            "PUT" => app.put(case.path),
            _ => app.post(case.path),
        }
        .header("sec-fetch-site", "cross-site")
        .header("content-type", case.content_type);
        if let Some(accept) = case.accept {
            request = request.header("accept", accept);
        }
        if let Some(token) = case.bad_token.as_deref() {
            request = request.header("x-xsrf-token", token);
        }
        let res = request.body(case.body.clone()).await;

        assert_eq!(
            res.status(),
            403,
            "case {index} {case:?}: expected 403, body: {}",
            res.text()
        );
        assert_eq!(
            res.header("x-csrf-error").unwrap_or_default(),
            "token-mismatch",
            "case {index} {case:?}: missing X-CSRF-Error header"
        );
    }
    Ok(())
}
