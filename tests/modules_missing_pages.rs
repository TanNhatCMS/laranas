//! Unit tests for the `missing_pages` module (Req 4.13): rule matching, the
//! `/api/` exclusion, the method restriction, the external-origin allowlist,
//! the disabled flag and the invalid `APP_URL` fallback.

use app::http::handlers::pages;
use app::http::middleware::HandleInertiaRequests;
use app::modules::missing_pages::{self, LaranasRedirector};
use laravel::Application;
use laravel::event;
use laravel::http::Method;
use laravel::testing::MakesHttpRequests;
use spatie_missing_page_redirector::events::{RedirectNotFound, RouteWasHit};
use spatie_missing_page_redirector::{RedirectRule, RedirectRules, RedirectsMissingPages};

const ORIGIN: &str = "https://example.com";

fn rules(pairs: &[(&str, &str)]) -> RedirectRules {
    RedirectRules::new(
        pairs
            .iter()
            .map(|(from, to)| RedirectRule::new(from, to).expect("valid rule")),
    )
}

fn redirector(pairs: &[(&str, &str)]) -> RedirectsMissingPages<LaranasRedirector> {
    RedirectsMissingPages::new(LaranasRedirector::new(rules(pairs)), ORIGIN).expect("origin")
}

/// Application with the module's provider and `configure`, plus the given
/// middleware. `None` installs the module through `install` instead.
fn application(envs: &[(&str, &str)], middleware: Option<RedirectsMissingPages<LaranasRedirector>>) -> Application {
    let mut all = vec![
        ("URL_SIGNER_KEY", "test-url-signer-key-0123456789abcdefghij"),
        ("APP_URL", ORIGIN),
    ];
    all.retain(|(key, _)| !envs.iter().any(|(name, _)| name == key));
    all.extend_from_slice(envs);
    let middleware = std::sync::Mutex::new(middleware);
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs(all)
        .with_providers(|providers| {
            providers.add(missing_pages::provider());
            // The global schedule (src/console) references the health commands.
            providers.add(app::modules::health::provider());
            providers.add(app::modules::suspicious_login::provider());
        })
        .with_config(missing_pages::configure)
        .with_routing(|routing, _| {
            routing.routes(|routes| {
                routes.get("/ping", || async { "pong" });
            });
        })
        .with_auth(|auth, _| {
            auth.session::<laravel::model::Users<app::models::User>>();
        })
        .with_routing(|routing, _| {
            routing.web(|routes| {
                routes.get("/login", pages::show_login);
                routes.get("/", pages::home);
            });
        })
        .with_middleware(move |config, app_config| {
            config.web(|web| {
                web.append(laravel::inertia::middleware(HandleInertiaRequests));
            });
            config.trust_hosts(["localhost", "example.com"]);
            match middleware.lock().unwrap().take() {
                Some(middleware) => {
                    config.append(middleware);
                }
                None => missing_pages::install(config, app_config),
            }
        })
        .create()
}

#[tokio::test]
async fn matching_rule_redirects_and_dispatches_route_was_hit() {
    let app = application(&[], Some(redirector(&[("/old", "/landing")])));
    app.scope(async || {
        let events = event::fake();

        app.get("/old")
            .await
            .assert_status(301)
            .assert_header("location", "/landing");

        events.assert_dispatched_times::<RouteWasHit>(1);
        events.assert_dispatched_where::<RouteWasHit>(|event| event.missing_url == "/old" && event.route == "/landing");
        events.assert_not_dispatched::<RedirectNotFound>();
    })
    .await;
}

#[tokio::test]
async fn unmatched_path_keeps_the_original_404() {
    let app = application(&[], Some(redirector(&[("/old", "/landing")])));
    app.scope(async || {
        let events = event::fake();

        let response = app.get("/unknown").await;
        response.assert_not_found();
        assert!(response.header("location").is_none());

        events.assert_dispatched_times::<RedirectNotFound>(1);
        events.assert_not_dispatched::<RouteWasHit>();
    })
    .await;
}

#[tokio::test]
async fn existing_route_is_never_replaced_by_a_rule() {
    let app = application(&[], Some(redirector(&[("/login", "/landing")])));
    app.scope(async || {
        let events = event::fake();

        app.get("/login").await.assert_ok();

        events.assert_nothing_dispatched();
    })
    .await;
}

#[tokio::test]
async fn api_paths_keep_their_404_even_when_a_rule_matches() {
    let app = application(&[], Some(redirector(&[("/api/v1/old", "/landing")])));
    app.scope(async || {
        let events = event::fake();

        let response = app.get("/api/v1/old").await;
        response.assert_not_found();
        assert!(response.header("location").is_none());

        events.assert_not_dispatched::<RouteWasHit>();
    })
    .await;
}

#[tokio::test]
async fn only_get_and_head_are_redirected() {
    let app = application(&[], Some(redirector(&[("/old", "/landing")])));
    app.scope(async || {
        let events = event::fake();

        app.request(Method::HEAD, "/old")
            .await
            .assert_status(301)
            .assert_header("location", "/landing");
        events.assert_dispatched_times::<RouteWasHit>(1);

        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            let response = app.request(method.clone(), "/old").await;
            let status = response.status().as_u16();
            assert!(!(300..400).contains(&status), "{method} /old answered {status}");
            assert!(response.header("location").is_none());
        }
        events.assert_dispatched_times::<RouteWasHit>(1);
    })
    .await;
}

#[tokio::test]
async fn external_target_needs_an_allowlisted_origin() {
    let pairs = [("/old", "https://cdn.example.org/new")];

    let app = application(&[], Some(redirector(&pairs)));
    app.scope(async || {
        let events = event::fake();
        app.get("/old").await.assert_not_found();
        events.assert_dispatched_times::<RedirectNotFound>(1);
        events.assert_not_dispatched::<RouteWasHit>();
        drop(events);
    })
    .await;

    let allowed = redirector(&pairs)
        .allow_external_origin("https://cdn.example.org")
        .expect("allowed origin");
    let app = application(&[], Some(allowed));
    app.scope(async || {
        let events = event::fake();
        app.get("/old")
            .await
            .assert_status(301)
            .assert_header("location", "https://cdn.example.org/new");
        events.assert_dispatched_times::<RouteWasHit>(1);
    })
    .await;
}

#[tokio::test]
async fn host_headers_never_extend_the_allowlist() {
    let app = application(&[], Some(redirector(&[("/old", "https://attacker.test/new")])));

    app.scope(async || {
        app.get("/old")
            .header("host", "attacker.test")
            .header("x-forwarded-host", "attacker.test")
            .await
            .assert_not_found();
    })
    .await;
}

#[tokio::test]
async fn disabled_flag_skips_lookup_and_events() {
    let pairs = [("/old", "/landing")];

    // Same setup enabled: proves the rule would fire without the flag.
    let app = application(&[], Some(redirector(&pairs)));
    app.scope(async || {
        app.get("/old").await.assert_status(301);
    })
    .await;

    let app = application(
        &[("MISSING_PAGE_REDIRECTOR_ENABLED", "false")],
        Some(redirector(&pairs)),
    );
    app.scope(async || {
        let events = event::fake();

        let response = app.get("/old").await;
        response.assert_not_found();
        assert!(response.header("location").is_none());

        events.assert_nothing_dispatched();
    })
    .await;
}

#[tokio::test]
async fn invalid_app_url_installs_nothing_and_the_app_still_serves() {
    let app = application(&[("APP_URL", "not a url")], None);
    app.scope(async || {
        let events = event::fake();

        app.get("/login").await.assert_ok();
        app.get("/").await.assert_status(302);
        app.get("/unknown").await.assert_not_found();

        // No middleware installed, so not even a miss event is raised.
        events.assert_nothing_dispatched();
    })
    .await;
}

#[tokio::test]
async fn shipped_configuration_has_no_active_rules() {
    assert!(missing_pages::LEGACY_REDIRECTS.is_empty());

    let app = application(&[], None);
    app.scope(async || {
        let events = event::fake();

        app.get("/old").await.assert_not_found();

        events.assert_not_dispatched::<RouteWasHit>();
    })
    .await;
}
