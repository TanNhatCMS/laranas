//! Provider-removal smoke test (Req 10.12, 10.11).
//!
//! `app::configure()` registers all five module providers in one block, so the
//! shipped builder cannot be booted "minus one provider". These tests build the
//! application from scratch instead (as `modules_missing_pages.rs` does), register
//! every provider except one, and still call every module hook (`configure`,
//! `install`, `schedule`, `CachePublic`, `device_cookie`) and mount every module
//! route. The module code stays compiled and linked; only its provider line is gone.
//!
//! - `bare_*` / `half_wired_*` for `missing_pages`: the original two cases (hooks not
//!   wired / hooks wired).
//! - `half_wired_without_<module>_provider`: one case per provider-backed module. Boot
//!   must succeed, the module's own routes must answer without a panic (documented
//!   status below), and unrelated routes (`/ping`, `/login`, `/`) keep working.
//!
//! No database is used: the API routes are mounted without JwtAuth (the real app's 401 guard),
//! so a guest is redirected to /login on API and page routes alike, before any query runs.

use app::http::handlers::pages;
use app::http::middleware::HandleInertiaRequests;
use app::modules::{csp, health, missing_pages, query_listing, response_cache, suspicious_login};
use app::routes::areas::{mount_api_admin, mount_api_manager, mount_api_member, mount_pages, mount_public};
use laravel::Application;
use laravel::schedule::Schedule;
use laravel::testing::MakesHttpRequests;

const ORIGIN: &str = "https://example.com";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Omit {
    ResponseCache,
    QueryListing,
    SuspiciousLogin,
    MissingPages,
    Health,
    Csp,
}

/// `wire_module_hooks == false` skips `configure`/`install` of every module (`bare`).
fn application(omit: Omit, wire_module_hooks: bool) -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("URL_SIGNER_KEY", "test-url-signer-key-0123456789abcdefghij"),
            ("APP_URL", ORIGIN),
            ("CACHE_STORE", "memory"),
            ("RESPONSE_CACHE_DRIVER", "memory"),
            ("SESSION_DRIVER", "memory"),
            ("SUSPICIOUS_LOGIN_GEOLOCATION", "null"),
            ("HEALTH_SECRET_TOKEN", "test-health-secret-token"),
            // `src/testing.rs` is not used here, so CSP is on unless the guard skips it.
            ("CSP_ENABLED", "true"),
        ])
        .with_providers(move |providers| {
            if omit != Omit::ResponseCache {
                providers.add(response_cache::provider());
            }
            if omit != Omit::QueryListing {
                providers.add(query_listing::provider());
            }
            if omit != Omit::SuspiciousLogin {
                providers.add(suspicious_login::provider());
            }
            if omit != Omit::MissingPages {
                providers.add(missing_pages::provider());
            }
            if omit != Omit::Health {
                providers.add(health::provider());
            }
            if omit != Omit::Csp {
                providers.add(csp::provider());
            }
        })
        .with_config(move |config, env| {
            if wire_module_hooks {
                response_cache::configure(config, env);
                query_listing::configure(config, env);
                suspicious_login::configure(config, env);
                missing_pages::configure(config, env);
                health::configure(config, env);
                csp::configure(config, env);
            }
        })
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
                routes.prefix("/api/v1").group(|api| {
                    mount_api_member(api);
                    mount_api_manager(api);
                    api.prefix("/admin").group(mount_api_admin);
                });
                mount_public(routes);
                mount_pages(routes);
            });
        })
        .with_middleware(move |config, app_config| {
            if wire_module_hooks {
                csp::install(config, app_config);
            }
            config.web(|web| {
                if wire_module_hooks {
                    web.append(response_cache::CachePublic::new());
                }
                web.append(laravel::inertia::middleware(HandleInertiaRequests));
                if wire_module_hooks {
                    web.append(suspicious_login::device_cookie());
                }
            });
            config.trust_hosts(["localhost", "example.com"]);
            if wire_module_hooks {
                missing_pages::install(config, app_config);
            }
        })
        .create()
}

#[test]
fn pure_functions_run_without_the_provider() {
    assert!(missing_pages::LEGACY_REDIRECTS.is_empty());
    assert!(missing_pages::rules().is_ok());
}

/// Routes that belong to no provider-backed module.
async fn unrelated_routes_answer(app: &Application) {
    app.get("/ping").await.assert_ok();
    app.get("/login").await.assert_ok();
    app.get("/").await.assert_status(302);
}

async fn assert_redirects_to_login(app: &Application, path: &str) {
    let response = app.get(path).await;
    response.assert_status(302);
    let location = response.header("location").map(|value| value.to_string());
    assert!(
        location.as_deref().is_some_and(|l| l.ends_with("/login")),
        "{path}: expected a redirect to /login, got {location:?}"
    );
}

#[tokio::test]
async fn bare_application_without_missing_pages_provider_serves_routes() {
    let app = application(Omit::MissingPages, false);
    app.scope(async || {
        unrelated_routes_answer(&app).await;
        // An unknown path stays a plain 404 with no redirect.
        let response = app.get("/old").await;
        response.assert_not_found();
        assert!(response.header("location").is_none());
    })
    .await;
}

#[tokio::test]
async fn half_wired_application_without_missing_pages_provider_serves_routes() {
    let app = application(Omit::MissingPages, true);
    app.scope(async || {
        unrelated_routes_answer(&app).await;
        // `install` found no provider config and installed nothing: plain 404, no redirect.
        let response = app.get("/old").await;
        response.assert_not_found();
        assert!(response.header("location").is_none());
        // The rules endpoint needs a signed-in user; the unguarded test mount sends a guest to /login.
        assert_redirects_to_login(&app, "/api/v1/admin/redirect-rules").await;
    })
    .await;
}

#[tokio::test]
async fn half_wired_without_response_cache_provider() {
    let app = application(Omit::ResponseCache, true);
    app.scope(async || {
        // `CachePublic` finds no `ResponseCache` and serves the page uncached (200), twice.
        app.get("/login").await.assert_ok();
        app.get("/login").await.assert_ok();
        unrelated_routes_answer(&app).await;
        assert_redirects_to_login(&app, "/api/v1/share-links").await;
    })
    .await;
}

#[tokio::test]
async fn half_wired_without_query_listing_provider() {
    let app = application(Omit::QueryListing, true);
    app.scope(async || {
        // Listing routes answer from their auth check (guest: redirect to /login), before any query runs.
        assert_redirects_to_login(&app, "/api/v1/share-links").await;
        // `require_manager_or_admin` answers a guest with the 403 envelope.
        app.get("/api/v1/manager/share-links").await.assert_status(403);
        assert_redirects_to_login(&app, "/api/v1/admin/users").await;
        assert_redirects_to_login(&app, "/share-links").await;
        assert_redirects_to_login(&app, "/admin/users").await;
        // The handler-side config falls back to the library defaults instead of panicking.
        let config = query_listing::runtime_config();
        assert!(!config.disable_invalid_filter_query_exception);
        unrelated_routes_answer(&app).await;
    })
    .await;
}

#[tokio::test]
async fn half_wired_without_suspicious_login_provider() {
    let app = application(Omit::SuspiciousLogin, true);
    app.scope(async || {
        // `device_cookie()` warns and passes through: no device cookie is issued.
        let response = app.get("/ping").await;
        response.assert_ok();
        assert!(
            !response
                .headers()
                .get_all("set-cookie")
                .iter()
                .any(|value| value.to_str().is_ok_and(|v| v.contains("device"))),
            "device cookie must not be issued without the provider"
        );
        assert_redirects_to_login(&app, "/api/v1/security/logins").await;
        app.get("/api/v1/manager/login-attempts").await.assert_status(403);
        assert_redirects_to_login(&app, "/api/v1/admin/login-attempts").await;
        assert_redirects_to_login(&app, "/security/logins").await;
        assert_redirects_to_login(&app, "/admin/login-attempts").await;
        // The daily prune is not registered, and registering must not panic.
        suspicious_login::schedule(&mut Schedule::default(), &laravel::config());
        unrelated_routes_answer(&app).await;
    })
    .await;
}

#[tokio::test]
async fn half_wired_without_missing_pages_provider() {
    let app = application(Omit::MissingPages, true);
    app.scope(async || {
        assert_redirects_to_login(&app, "/api/v1/admin/redirect-rules").await;
        let response = app.get("/old").await;
        response.assert_not_found();
        assert!(response.header("location").is_none());
        unrelated_routes_answer(&app).await;
    })
    .await;
}

#[tokio::test]
async fn half_wired_without_health_provider() {
    let app = application(Omit::Health, true);
    app.scope(async || {
        // 503 JSON `{"status":"unavailable"}`: no checks can run without the provider.
        app.get("/health").await.assert_status(503);
        // A blank configured token still answers 403 first; with a token configured the library
        // compares it, which needs the provider, so every request gets the same 503.
        app.get("/health/json").await.assert_status(503);
        app.get("/health/json")
            .header("X-Secret-Token", "test-health-secret-token")
            .await
            .assert_status(503);
        assert_redirects_to_login(&app, "/admin/health").await;
        // No snapshot, no panic; scheduling registers nothing.
        assert!(health::latest_snapshot().await.expect("no error").is_none());
        health::schedule(&mut Schedule::default(), &laravel::config());
        unrelated_routes_answer(&app).await;
    })
    .await;
}

#[tokio::test]
async fn half_wired_without_csp_provider() {
    let app = application(Omit::Csp, true);
    app.scope(async || {
        // `install` wraps `AddCspHeaders` in a guard that skips CSP (with a warning) without the provider.
        let response = app.get("/login").await;
        response.assert_ok();
        assert!(response.header("content-security-policy").is_none());
        assert!(response.header("content-security-policy-report-only").is_none());
        // The receiver does not need the provider.
        let report = r#"{"csp-report":{"document-uri":"https://example.com/login","violated-directive":"script-src","effective-directive":"script-src","blocked-uri":"https://evil.example/x.js"}}"#;
        app.post("/csp-report")
            .header("Content-Type", "application/csp-report")
            .body(report)
            .await
            .assert_status(204);
        unrelated_routes_answer(&app).await;
    })
    .await;
}
