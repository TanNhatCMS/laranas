//! Unit tests for the `response_cache` module (Req 1.8, 1.10; design F2).
//!
//! `src/app.rs` does not register the provider yet (task 11.2), so the tests
//! wire it themselves the same way `tests/response_cache_lifetime_prop.rs` does:
//! provider first, then `response_cache::configure`. `APP_DEBUG=true` makes the
//! library add `x-cache-status: HIT|MISS`, which is how a test tells whether
//! the handler ran.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use app::models::User;
use app::modules::response_cache;
use laravel::http::{Request, Response};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

const STATUS: &str = "x-cache-status";

fn wired(builder: laravel::foundation::ApplicationBuilder) -> laravel::foundation::ApplicationBuilder {
    builder
}

/// The real application (real `/login` route) with the cache wired in.
fn login_app() -> Application {
    wired(app::testing::configure())
        .with_envs([("APP_URL", "http://127.0.0.1:8000")])
        .create()
}

/// Same, but pointing the cache at a store that does not exist.
fn broken_store_app() -> Application {
    wired(app::testing::configure())
        .with_envs([
            ("APP_URL", "http://127.0.0.1:8000"),
            ("RESPONSE_CACHE_DRIVER", "no-such-store"),
        ])
        .create()
}

const PROBE_PATHS: [&str; 4] = ["/login", "/api/v1/probe", "/view/probe", "/file-request/probe"];
static RUNS: [AtomicUsize; 4] = [
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
];

/// The real application plus plain probe routes under the denied prefixes; the
/// web-group `CachePublic` decides from the request path.
fn probe_app() -> Application {
    wired(app::testing::configure())
        .with_envs([("APP_URL", "http://127.0.0.1:8000")])
        .with_routing(|routing, _| {
            routing.routes(|route| {
                for (index, path) in PROBE_PATHS.into_iter().enumerate().skip(1) {
                    route.get(path, move |_request: Request| async move {
                        let run = RUNS[index].fetch_add(1, Ordering::SeqCst) + 1;
                        Response::new(format!("run {run}")).with_header("content-type", "text/html")
                    });
                }
            });
        })
        .create()
}
fn session_token(response: &TestResponse) -> String {
    response
        .session("_token")
        .and_then(|value| value.as_str())
        .expect("guest session has a CSRF token")
        .to_string()
}

#[laravel::test(app = login_app)]
async fn identical_login_requests_run_the_handler_once(app: Application) -> laravel::Result<()> {
    let first = app.get("/login").await;
    first.assert_successful();
    first.assert_header(STATUS, "MISS");

    let second = app.get("/login").with_cookies_from(&first).await;
    second.assert_successful();
    second.assert_header(STATUS, "HIT");

    // Same session on both requests, so the replayed token is that session's token.
    let token = session_token(&second);
    assert_eq!(token, session_token(&first));
    assert_eq!(
        first.text().replace(&token, "<token>"),
        second.text().replace(&token, "<token>")
    );
    Ok(())
}

#[laravel::test(app = login_app)]
async fn second_response_carries_the_second_sessions_csrf_token(app: Application) -> laravel::Result<()> {
    let first = app.get("/login").await;
    first.assert_header(STATUS, "MISS");
    let first_token = session_token(&first);

    let second = app.get("/login").await;
    second.assert_header(STATUS, "HIT");
    let second_token = session_token(&second);

    assert_ne!(first_token, second_token, "each guest gets its own session token");
    assert!(
        !second.text().contains(&first_token),
        "the first guest's token must not leak into the replayed page"
    );
    // Whatever token the page embeds is the second session's: a token-free
    // page passes trivially, a page that embeds one must embed the second's.
    if first.text().contains(&first_token) {
        assert!(second.text().contains(&second_token));
    }
    Ok(())
}

#[laravel::test(app = login_app)]
async fn two_guests_get_the_same_markup_and_different_tokens(app: Application) -> laravel::Result<()> {
    let first = app.get("/login").await;
    let second = app.get("/login").await;
    second.assert_header(STATUS, "HIT");

    let (a, b) = (session_token(&first), session_token(&second));
    assert_ne!(a, b);
    assert_eq!(
        first.text().replace(&a, "<token>"),
        second.text().replace(&b, "<token>"),
        "markup is identical apart from the CSRF token"
    );
    Ok(())
}

#[laravel::test(app = login_app)]
async fn inertia_visits_to_login_bypass_the_cache(app: Application) -> laravel::Result<()> {
    app.get("/login").await.assert_header(STATUS, "MISS");
    app.get("/login")
        .header("x-inertia", "true")
        .await
        .assert_header_missing(STATUS);
    Ok(())
}

#[laravel::test(app = login_app)]
async fn signed_in_user_never_receives_the_cached_guest_page(app: Application) -> laravel::Result<()> {
    let user = User::factory().member().create().await?;

    // Warm the cache with the guest page, then ask as a signed-in user.
    app.get("/login").await.assert_header(STATUS, "MISS");
    app.get("/login").await.assert_header(STATUS, "HIT");
    let signed_in = app.get("/login").acting_as(&user).await;
    signed_in.assert_redirect();
    signed_in.assert_header_missing(STATUS);

    // And the guest page is still served to guests afterwards.
    app.get("/login").await.assert_header(STATUS, "HIT");
    Ok(())
}

#[derive(Default)]
struct MessageVisitor(String);

impl Visit for MessageVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.0.push_str(&format!("{}={value:?} ", field.name()));
    }
}

#[derive(Clone, Default)]
struct Collector(Arc<Mutex<Vec<(Level, String)>>>);

impl Subscriber for Collector {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut visitor = MessageVisitor::default();
        event.record(&mut visitor);
        self.0.lock().unwrap().push((*event.metadata().level(), visitor.0));
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

#[laravel::test(app = broken_store_app)]
async fn clear_error_is_logged_and_returned(_app: Application) -> laravel::Result<()> {
    let collector = Collector::default();
    let guard = tracing::subscriber::set_default(collector.clone());
    let result = response_cache::clear().await;
    drop(guard);

    assert!(result.is_err(), "clear() must return the backend error");
    let events = collector.0.lock().unwrap().clone();
    assert!(
        events
            .iter()
            .any(|(level, text)| *level == Level::ERROR && text.contains("response cache clear failed")),
        "expected an ERROR event, got {events:?}"
    );
    Ok(())
}

#[laravel::test(app = login_app)]
async fn clear_succeeds_and_forces_a_new_render(app: Application) -> laravel::Result<()> {
    app.get("/login").await.assert_header(STATUS, "MISS");
    app.get("/login").await.assert_header(STATUS, "HIT");
    response_cache::clear().await?;
    app.get("/login").await.assert_header(STATUS, "MISS");
    Ok(())
}

#[laravel::test(app = probe_app)]
async fn denied_prefixes_are_never_cached(app: Application) -> laravel::Result<()> {
    // The probe handlers return plain cacheable `text/html`; the library
    // caches such a route when wrapped in `CacheResponse` directly, so a
    // missing cache here comes from the deny rule in `CachePublic`.

    for (index, path) in PROBE_PATHS.iter().enumerate().skip(1) {
        let first = app.get(path).await;
        let second = app.get(path).await;
        first.assert_header_missing(STATUS);
        second.assert_header_missing(STATUS);
        assert_eq!(
            RUNS[index].load(Ordering::SeqCst),
            2,
            "{path} must run its handler every time"
        );
        assert_ne!(first.text(), second.text(), "{path} must not replay a stored body");
    }
    Ok(())
}
