//! Property 28: a CSP-protected response's header nonce equals every nonce in
//! its body, and no two responses share a nonce.
//!
//! **Validates: Requirements 14.14, 14.16, 14.17**
//!
//! Runs the real application with `CSP_ENABLED=true` and the response cache
//! wired, over generated sequences of guest `/login` and member `/` requests.
//! `APP_DEBUG=true` makes the cache library add `x-cache-status`, so a cache
//! hit would show up as that header (the `/login` handler must run every time).

use std::collections::HashSet;

use app::models::User;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 8;

#[derive(Debug, Clone, Copy)]
enum Visit {
    LoginAsGuest,
    HomeAsMember,
}

fn sequence() -> impl Strategy<Value = Vec<Visit>> {
    prop::collection::vec(prop_oneof![Just(Visit::LoginAsGuest), Just(Visit::HomeAsMember)], 2..=6)
}

fn sequences() -> Vec<Vec<Visit>> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = sequence();
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn csp_app() -> Application {
    app::testing::configure()
        .with_envs([("APP_URL", "http://127.0.0.1:8000"), ("CSP_ENABLED", "true")])
        .create()
}

/// The nonce in `script-src` and in `style-src`; both must be the same value.
fn header_nonce(policy: &str) -> String {
    let nonces: Vec<String> = ["script-src", "style-src"]
        .iter()
        .map(|directive| {
            let section = policy
                .split(';')
                .map(str::trim)
                .find(|part| part.starts_with(directive))
                .unwrap_or_else(|| panic!("no {directive} in `{policy}`"));
            let start = section
                .find("'nonce-")
                .unwrap_or_else(|| panic!("no nonce in {directive}: `{section}`"))
                + "'nonce-".len();
            let end = section[start..].find('\'').expect("closing quote") + start;
            section[start..end].to_string()
        })
        .collect();
    assert!(!nonces[0].is_empty());
    assert_eq!(nonces[0], nonces[1], "script-src and style-src nonces differ");
    nonces[0].clone()
}

fn body_nonces(html: &str) -> Vec<String> {
    html.match_indices(" nonce=\"")
        .map(|(at, found)| {
            let start = at + found.len();
            let end = html[start..].find('"').expect("closing quote") + start;
            html[start..end].to_string()
        })
        .collect()
}

#[laravel::test(app = csp_app)]
async fn header_and_body_nonces_agree_and_are_never_reused(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let mut seen = HashSet::new();
    let mut tagged_bodies = 0usize;
    let mut total = 0usize;

    for (n, visits) in sequences().into_iter().enumerate() {
        for (step, visit) in visits.iter().enumerate() {
            let response = match visit {
                Visit::LoginAsGuest => app.get("/login").await,
                Visit::HomeAsMember => app.get("/").acting_as(&member).await,
            };
            let at = format!("sequence {n}, step {step}, {visit:?}");
            response.assert_successful();
            response.assert_header_missing("x-cache-status");

            let policy = response
                .header("content-security-policy")
                .unwrap_or_else(|| panic!("{at}: no Content-Security-Policy header"))
                .to_string();
            let nonce = header_nonce(&policy);
            let in_body = body_nonces(&response.text());
            total += 1;
            if !in_body.is_empty() {
                tagged_bodies += 1;
            }
            for found in &in_body {
                assert_eq!(found, &nonce, "{at}: body nonce differs from the header nonce");
            }
            assert!(seen.insert(nonce.clone()), "{at}: nonce {nonce} was already used");
        }
    }

    assert!(
        tagged_bodies > 0,
        "none of the {total} bodies carried a nonce attribute (no Vite tag rendered in tests)"
    );
    Ok(())
}
