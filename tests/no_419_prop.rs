//! Feature: rust-framework-upgrade, Property 3: No route returns status 419.
//!
//! **Validates: Requirements 6.3**
//!
//! Routes come from `AREA_ROUTES`. Method, header and CSRF-token combinations are drawn
//! by proptest and replayed inside one rolled-back transaction. A failed CSRF check must
//! surface as 403 (never the retired 419), so any 419 is a violation.

use app::models::User;
use app::routes::areas::AREA_ROUTES;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 150;

#[derive(Debug, Clone)]
struct Probe {
    route: usize,
    method: &'static str,
    fetch_site: Option<&'static str>,
    xsrf: Option<String>,
    csrf: Option<String>,
    bearer: Option<String>,
    content_type: Option<&'static str>,
    signed_in: bool,
}

fn probes() -> Vec<Probe> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let token = proptest::option::of("[A-Za-z0-9%=]{0,40}");
    let strategy = (
        0..AREA_ROUTES.len(),
        prop_oneof![Just("GET"), Just("POST"), Just("PUT"), Just("PATCH"), Just("DELETE")],
        proptest::option::of(prop_oneof![
            Just("cross-site"),
            Just("same-site"),
            Just("same-origin"),
            Just("none")
        ]),
        token.clone(),
        token.clone(),
        token,
        proptest::option::of(prop_oneof![
            Just("application/json"),
            Just("application/x-www-form-urlencoded"),
            Just("application/csp-report")
        ]),
        any::<bool>(),
    );
    (0..CASES)
        .map(|_| {
            let (route, method, fetch_site, xsrf, csrf, bearer, content_type, signed_in) =
                strategy.new_tree(&mut runner).expect("generate").current();
            Probe {
                route,
                method,
                fetch_site,
                xsrf,
                csrf,
                bearer,
                content_type,
                signed_in,
            }
        })
        .collect()
}

fn application() -> Application {
    app::testing::configure()
        .with_envs([("CSP_REPORT_RATE_LIMIT_PER_MINUTE", "100000")])
        .create()
}

#[laravel::test(app = application)]
async fn no_route_returns_419(app: Application) -> laravel::Result<()> {
    let user = User::factory().member().create().await?;

    let mut failures = Vec::new();
    for probe in probes() {
        let path = AREA_ROUTES[probe.route].path;
        let mut request = match probe.method {
            "GET" => app.get(path),
            "POST" => app.post(path),
            "PUT" => app.put(path),
            "PATCH" => app.patch(path),
            _ => app.delete(path),
        };
        if let Some(value) = probe.fetch_site {
            request = request.header("sec-fetch-site", value);
        }
        if let Some(value) = &probe.xsrf {
            request = request.header("x-xsrf-token", value.as_str());
        }
        if let Some(value) = &probe.csrf {
            request = request.header("x-csrf-token", value.as_str());
        }
        if let Some(value) = &probe.bearer {
            request = request.header("authorization", format!("Bearer {value}").as_str());
        }
        if let Some(value) = probe.content_type {
            request = request.header("content-type", value);
        }
        let response = if probe.signed_in {
            request.acting_as(&user).await
        } else {
            request.await
        };
        if response.status().as_u16() == 419 {
            failures.push(format!("{probe:?} returned 419"));
        }
    }
    assert!(failures.is_empty(), "419 responses:\n{}", failures.join("\n"));
    Ok(())
}
