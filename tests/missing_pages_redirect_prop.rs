//! Property test for the missing-page redirector guards (Req 4.6, 4.7).

use app::http::handlers::pages;
use app::modules::missing_pages::LaranasRedirector;
use laravel::Application;
use laravel::http::Method;
use laravel::testing::MakesHttpRequests;
use proptest::prelude::*;
use spatie_missing_page_redirector::{RedirectRule, RedirectRules, RedirectsMissingPages};

const TARGET: &str = "/landing";

fn application(sources: &[String]) -> Application {
    let rules = RedirectRules::new(
        sources
            .iter()
            .map(|source| RedirectRule::new(source, TARGET).expect("valid rule")),
    );
    let middleware = RedirectsMissingPages::new(LaranasRedirector::new(rules), "https://example.com").expect("origin");
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("URL_SIGNER_KEY", "test-url-signer-key-0123456789abcdefghij"),
            ("APP_URL", "https://example.com"),
        ])
        .with_routing(|routing, _| {
            // The app's auth-page markers require these two routes to exist.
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

fn method() -> impl Strategy<Value = Method> {
    prop_oneof![
        Just(Method::GET),
        Just(Method::HEAD),
        Just(Method::POST),
        Just(Method::PUT),
        Just(Method::PATCH),
        Just(Method::DELETE),
        Just(Method::OPTIONS),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    // Feature: spatie-rust-libs-integration, Property 9: Redirect rules only ever fire for GET/HEAD and never for `/api/`
    // **Validates: Requirements 4.6, 4.7**
    #[test]
    fn rules_fire_only_for_get_head_outside_api(
        method in method(),
        under_api in any::<bool>(),
        segment in "p[a-z]{1,7}",
        extra in prop::collection::vec("/[a-z]{1,8}", 0..3),
    ) {
        let path = if under_api { format!("/api/{segment}") } else { format!("/{segment}") };
        // A rule that matches the request path exactly, plus unrelated ones.
        let mut sources = vec![path.clone()];
        sources.extend(extra);
        let app = application(&sources);

        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let response = runtime.block_on(async { app.request(method.clone(), &path).await });

        let should_redirect = matches!(method, Method::GET | Method::HEAD) && !under_api;
        if should_redirect {
            response.assert_status(301).assert_header("location", TARGET);
        } else {
            let status = response.status().as_u16();
            prop_assert!(
                !(300..400).contains(&status),
                "{} {} unexpectedly answered {}", method, path, status
            );
            prop_assert!(response.header("location").is_none());
        }
    }
}
