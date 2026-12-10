//! Feature: spatie-rust-libs-integration, Property 19: every Area_Route response
//! status matches the access matrix for every Role_Tier.
//!
//! **Validates: Requirements 11.4, 11.5, 11.13**
//!
//! Driven by `AREA_ROUTES`. Guest, Member, Manager and Admin users come from the
//! factory states; route/tier pairs are drawn by proptest (the generator covers
//! the whole 17 x 4 matrix), then replayed inside one rolled-back transaction.

use app::models::User;
use app::routes::areas::{AREA_ROUTES, Area, AreaRoute, Kind};
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 200;
const CSP_REPORT: &str =
    r#"{"csp-report":{"document-uri":"http://localhost/","violated-directive":"script-src","blocked-uri":"inline"}}"#;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tier {
    Guest,
    Member,
    Manager,
    Admin,
}

fn rank(tier: Tier) -> u8 {
    match tier {
        Tier::Guest => 0,
        Tier::Member => 1,
        Tier::Manager => 2,
        Tier::Admin => 3,
    }
}

fn required(area: Area) -> u8 {
    match area {
        Area::Public => 0,
        Area::Member => 1,
        Area::Manager => 2,
        Area::Admin => 3,
    }
}

fn pairs() -> Vec<(usize, Tier)> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = (
        0..AREA_ROUTES.len(),
        prop_oneof![
            Just(Tier::Guest),
            Just(Tier::Member),
            Just(Tier::Manager),
            Just(Tier::Admin)
        ],
    );
    let mut out: Vec<(usize, Tier)> = (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect();
    // Guarantee full coverage of the matrix on top of the random draws.
    for index in 0..AREA_ROUTES.len() {
        for tier in [Tier::Guest, Tier::Member, Tier::Manager, Tier::Admin] {
            out.push((index, tier));
        }
    }
    out
}

fn check(route: &AreaRoute, tier: Tier, status: u16, location: Option<String>, body: &str) -> Result<(), String> {
    let ctx = format!("{} {} as {tier:?}", route.method, route.path);
    let is_redirect = (300..400).contains(&status);
    match route.kind {
        Kind::Probe => {
            if route.path == "/health" {
                // No guard. 200 healthy, 503 unhealthy or no snapshot yet (F18).
                if !matches!(status, 200 | 503) {
                    return Err(format!("{ctx}: got {status}, expected 200 or 503"));
                }
            } else if status != 403 && status != 200 {
                // Token-gated; no token header is sent, so 403 (never 401 or redirect).
                return Err(format!("{ctx}: got {status}, expected 403 without token"));
            }
            Ok(())
        }
        Kind::Api => {
            let expected = if rank(tier) >= required(route.area) {
                None
            } else if tier == Tier::Guest {
                Some(401)
            } else {
                Some(403)
            };
            match expected {
                Some(code) if status != code => Err(format!("{ctx}: got {status}, expected {code}")),
                None if !(200..300).contains(&status) => Err(format!("{ctx}: got {status}, expected 2xx")),
                _ if location.is_some() => Err(format!("{ctx}: API route redirected to {location:?}")),
                _ => Ok(()),
            }
        }
        Kind::Report => {
            // Public, token-less receiver: every tier gets 204 with an empty body.
            if status != 204 {
                return Err(format!("{ctx}: got {status}, expected 204"));
            }
            if !body.is_empty() {
                return Err(format!("{ctx}: expected an empty body, got {body:?}"));
            }
            Ok(())
        }
        Kind::Page => {
            if route.path == "/login" {
                // Guests see the form; signed-in users are bounced by RedirectIfAuthenticated.
                return if tier == Tier::Guest {
                    (status == 200)
                        .then_some(())
                        .ok_or(format!("{ctx}: got {status}, expected 200"))
                } else {
                    is_redirect
                        .then_some(())
                        .ok_or(format!("{ctx}: got {status}, expected redirect"))
                };
            }
            if rank(tier) >= required(route.area) {
                return (status == 200)
                    .then_some(())
                    .ok_or(format!("{ctx}: got {status}, expected 200"));
            }
            let target = if tier == Tier::Guest { "/login" } else { "/" };
            if !is_redirect || location.as_deref() != Some(target) {
                return Err(format!(
                    "{ctx}: got {status} location {location:?}, expected redirect to {target}"
                ));
            }
            Ok(())
        }
    }
}

// Feature: spatie-rust-libs-integration, Property 19: Area_Route status matches the access matrix
/// The matrix posts to `/csp-report` far more than 30 times from one IP.
fn application() -> Application {
    app::testing::configure()
        .with_envs([("CSP_REPORT_RATE_LIMIT_PER_MINUTE", "100000")])
        .create()
}

#[laravel::test(app = application)]
async fn every_area_route_matches_the_access_matrix(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let manager = User::factory().manager().create().await?;
    let admin = User::factory().admin().create().await?;

    let mut failures = Vec::new();
    for (index, tier) in pairs() {
        let route = &AREA_ROUTES[index];
        let user = match tier {
            Tier::Guest => None,
            Tier::Member => Some(&member),
            Tier::Manager => Some(&manager),
            Tier::Admin => Some(&admin),
        };
        let response = if route.kind == Kind::Report {
            let request = app
                .post(route.path)
                .header("content-type", "application/csp-report")
                .body(CSP_REPORT);
            match user {
                Some(user) => request.acting_as(user).await,
                None => request.await,
            }
        } else {
            match user {
                Some(user) => app.get(route.path).acting_as(user).await,
                None => app.get(route.path).await,
            }
        };
        let status = response.status().as_u16();
        // The framework makes redirects absolute (`http://localhost/login`); compare the path.
        let location = response.header("location").map(|value| {
            let value = value.to_string();
            value
                .strip_prefix("http://localhost")
                .map(|path| if path.is_empty() { "/" } else { path })
                .unwrap_or(&value)
                .to_string()
        });
        if let Err(message) = check(route, tier, status, location, &response.text())
            && !failures.contains(&message)
        {
            failures.push(message);
        }
    }
    assert!(
        failures.is_empty(),
        "access matrix violations:\n{}",
        failures.join("\n")
    );
    Ok(())
}
