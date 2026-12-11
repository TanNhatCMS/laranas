//! Feature: rust-framework-upgrade, Property 9: Unsupported methods on API routes return JSON 405.
//!
//! **Validates: Requirements 9.4**
//!
//! Routes come from `AREA_ROUTES` (`Kind::Api`). Every API row is GET-only, so any other
//! method is unsupported. Requests are same-origin so CSRF never interferes, and are
//! replayed inside one rolled-back transaction.

use app::models::User;
use app::routes::areas::{AREA_ROUTES, Kind};
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct Probe {
    path: &'static str,
    method: &'static str,
    signed_in: bool,
}

fn probes() -> Vec<Probe> {
    let api: Vec<&'static str> = AREA_ROUTES
        .iter()
        .filter(|route| route.kind == Kind::Api)
        .map(|route| route.path)
        .collect();
    assert!(!api.is_empty(), "AREA_ROUTES has no API rows");
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = (
        0..api.len(),
        prop_oneof![Just("POST"), Just("PUT"), Just("PATCH"), Just("DELETE")],
        any::<bool>(),
    );
    (0..CASES)
        .map(|_| {
            let (route, method, signed_in) = strategy.new_tree(&mut runner).expect("generate").current();
            Probe {
                path: api[route],
                method,
                signed_in,
            }
        })
        .collect()
}

fn application() -> Application {
    app::testing::configure().create()
}

#[laravel::test(app = application)]
async fn unsupported_methods_return_json_405(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;

    let mut failures = Vec::new();
    for probe in probes() {
        let request = match probe.method {
            "POST" => app.post(probe.path),
            "PUT" => app.put(probe.path),
            "PATCH" => app.patch(probe.path),
            _ => app.delete(probe.path),
        }
        .header("sec-fetch-site", "same-origin");
        let response = if probe.signed_in {
            request.acting_as(&admin).await
        } else {
            request.await
        };
        let status = response.status().as_u16();
        let text = response.text();
        let body: Option<serde_json::Value> = serde_json::from_str(&text).ok();
        let expected = Some(serde_json::json!({ "message": "Method Not Allowed" }));
        if status != 405 || body != expected {
            failures.push(format!("{probe:?} -> {status} {text}"));
        }
    }
    assert!(failures.is_empty(), "not JSON 405:\n{}", failures.join("\n"));
    Ok(())
}
