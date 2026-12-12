//! Property test for the missing-page redirector external-origin allowlist (Req 4.8, 4.9).

use app::http::handlers::pages;
use app::modules::missing_pages::LaranasRedirector;
use laravel::Application;
use laravel::http::Method;
use laravel::testing::MakesHttpRequests;
use proptest::prelude::*;
use spatie_missing_page_redirector::{RedirectRule, RedirectRules, RedirectsMissingPages};

const APP_URL: &str = "https://example.com";
const PATH: &str = "/old-page";

fn application(target: &str, allowed: &[String]) -> Application {
    let rules = RedirectRules::new([RedirectRule::new(PATH, target).expect("valid rule")]);
    let mut middleware = RedirectsMissingPages::new(LaranasRedirector::new(rules), APP_URL).expect("origin");
    for origin in allowed {
        middleware = middleware.allow_external_origin(origin).expect("allowed origin");
    }
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("URL_SIGNER_KEY", "test-url-signer-key-0123456789abcdefghij"),
            ("APP_URL", APP_URL),
        ])
        .with_routing(|routing, _| {
            routing.routes(|routes| {
                routes.get("/login", pages::show_login);
                routes.get("/", pages::home);
            });
        })
        .with_middleware(move |config, _| {
            config.trust_hosts(["localhost", "example.com"]);
            config.append(middleware);
        })
        .create()
}

/// Origins of the form `scheme://hostN[:port]`, always different from `APP_URL`.
fn origin() -> impl Strategy<Value = String> {
    (
        prop_oneof![Just("https"), Just("http")],
        0u8..4,
        prop_oneof![Just(""), Just(":8443")],
    )
        .prop_map(|(scheme, host, port)| format!("{scheme}://ext{host}.test{port}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    // Feature: spatie-rust-libs-integration, Property 10: External redirect targets require the allowlist
    // **Validates: Requirements 4.8, 4.9**
    #[test]
    fn external_targets_redirect_only_when_allowed(
        target_origin in origin(),
        allowed in prop::collection::vec(origin(), 0..4),
        suffix in "/[a-z]{1,8}",
    ) {
        let target = format!("{target_origin}{suffix}");
        let app = application(&target, &allowed);

        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let response = runtime.block_on(async { app.request(Method::GET, PATH).await });

        if allowed.contains(&target_origin) {
            response.assert_status(301).assert_header("location", target.as_str());
        } else {
            let status = response.status().as_u16();
            prop_assert!(
                !(300..400).contains(&status),
                "{} not allowed but answered {}", target, status
            );
            prop_assert!(response.header("location").is_none());
        }
    }

    // Same-origin targets never need the allowlist.
    // **Validates: Requirements 4.8**
    #[test]
    fn same_origin_targets_redirect_without_allowlist(suffix in "/[a-z]{1,8}") {
        let target = format!("{APP_URL}{suffix}");
        let app = application(&target, &[]);

        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let response = runtime.block_on(async { app.request(Method::GET, PATH).await });

        response.assert_status(301).assert_header("location", target.as_str());
    }
}
