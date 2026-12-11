//! Property 8: a GET to any `/api/...` path that matches no registered route
//! is answered with 404 and the JSON body `{"message":"Not Found"}`.
//!
//! **Validates: Requirements 9.3**
//!
//! Every generated first segment starts with `zz`, so no path can match a real
//! route. The cases are drawn outside the test body and replayed inside the
//! single `#[laravel::test]` transaction.

use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 48;

fn path() -> impl Strategy<Value = String> {
    (
        prop_oneof![Just("/api"), Just("/api/v1")],
        "zz[a-z0-9_-]{0,10}",
        prop::collection::vec("[A-Za-z0-9_.-]{1,10}", 0..4),
        prop_oneof![
            Just(None),
            Just(Some("application/json")),
            Just(Some("*/*")),
            Just(Some("text/html"))
        ],
    )
        .prop_map(|(base, first, rest, accept)| {
            let mut path = format!("{base}/{first}");
            for segment in rest {
                path.push('/');
                path.push_str(&segment);
            }
            format!("{}|{}", accept.unwrap_or(""), path)
        })
}

fn cases() -> Vec<(String, String)> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = path();
    (0..CASES)
        .map(|_| {
            let value = strategy.new_tree(&mut runner).expect("generate").current();
            let (accept, path) = value.split_once('|').expect("separator");
            (accept.to_string(), path.to_string())
        })
        .collect()
}

#[laravel::test]
async fn unknown_api_paths_return_json_not_found(app: Application) -> laravel::Result<()> {
    for (index, (accept, path)) in cases().into_iter().enumerate() {
        let mut request = app.get(&path);
        if !accept.is_empty() {
            request = request.header("accept", accept.as_str());
        }
        let res = request.await;

        assert_eq!(res.status(), 404, "case {index} {path}: body: {}", res.text());
        let body: serde_json::Value = serde_json::from_str(&res.text())
            .unwrap_or_else(|e| panic!("case {index} {path}: body is not JSON ({e}): {}", res.text()));
        assert_eq!(
            body,
            serde_json::json!({"message": "Not Found"}),
            "case {index} {path}: unexpected body"
        );
    }
    Ok(())
}
