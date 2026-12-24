//! Property 2: CSRF gate admits exactly the exempt requests.
//!
//! **Validates: Requirements 6.6, 6.7, 6.8**
//!
//! Cross-site requests (`Sec-Fetch-Site` other than `same-origin`) are drawn over routes,
//! Bearer presence and generated token values. A request is exempt when it carries a Bearer
//! (`BearerSkipsForgery`) or targets a route registered with
//! `.without_middleware::<BearerSkipsForgery>()`; every other request must get the
//! Token_Mismatch_Response (403 + `X-CSRF-Error: token-mismatch`). The valid `X-XSRF-TOKEN`
//! branch is not drawn: the test client keeps no cookie jar between requests, so there is
//! no session to hold a token.

use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 120;

/// (method, path, exempt from CSRF by route definition)
const ROUTES: [(&str, &str, bool); 11] = [
    ("POST", "/api/v1/auth/login", true),
    ("POST", "/api/v1/auth/refresh", true),
    ("POST", "/api/v1/share/access", true),
    ("POST", "/api/v1/share/content", true),
    ("POST", "/api/v1/share/thumbnail", true),
    ("POST", "/api/v1/share/preview", true),
    ("POST", "/api/v1/file-requests/upload", true),
    ("POST", "/csp-report", true),
    ("POST", "/api/v1/auth/logout", false),
    ("POST", "/api/v1/file", false),
    ("PUT", "/api/v1/upload/part", false),
];

#[derive(Debug, Clone)]
struct Case {
    route: usize,
    bearer: Option<String>,
    cross_site: &'static str,
}

fn strategy() -> impl Strategy<Value = Case> {
    (
        0..ROUTES.len(),
        proptest::option::weighted(0.5, "[A-Za-z0-9._-]{1,64}"),
        prop_oneof![Just("cross-site"), Just("same-site"), Just("none")],
    )
        .prop_map(|(route, bearer, cross_site)| Case {
            route,
            bearer,
            cross_site,
        })
}

fn cases() -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = strategy();
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> Application {
    app::testing::configure()
        .with_envs([("CSP_REPORT_RATE_LIMIT_PER_MINUTE", "1000000")])
        .create()
}

// Feature: rust-framework-upgrade, Property 2: CSRF gate admits exactly the exempt requests
#[laravel::test(app = application)]
async fn csrf_gate_admits_exactly_the_exempt_requests(app: Application) -> laravel::Result<()> {
    let mut failures = Vec::new();
    for (n, case) in cases().iter().enumerate() {
        let (method, path, route_exempt) = ROUTES[case.route];
        let mut request = match method {
            "PUT" => app.put(path),
            _ => app.post(path),
        };
        request = request
            .header("sec-fetch-site", case.cross_site)
            .header("content-type", "application/json");
        if let Some(token) = &case.bearer {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let response = request.body("{}").await;

        let rejected = response.status().as_u16() == 403
            && response.header("x-csrf-error").unwrap_or_default() == "token-mismatch";
        let expect_rejected = case.bearer.is_none() && !route_exempt;
        if rejected != expect_rejected {
            failures.push(format!(
                "case {n} ({method} {path}, bearer={}, site={}): status {}, rejected={rejected}, expected {expect_rejected}",
                case.bearer.is_some(),
                case.cross_site,
                response.status().as_u16()
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
    Ok(())
}
