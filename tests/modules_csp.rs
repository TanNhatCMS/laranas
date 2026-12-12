//! Unit tests for the `csp` module (Req 14.8, 14.10, 14.11, 14.13, 14.18, 14.19, 14.24, 14.29, 14.35).
//!
//! `src/testing.rs` sets `CSP_ENABLED=false`; each app below turns it on. `APP_URL` is pinned so the
//! default report URL is predictable. Probe routes are plain global routes (no web group).

use std::sync::Mutex;

use app::models::User;
use app::modules::csp;
use app::modules::temp_dir;
use laravel::http::{Request, Response};
use laravel::testing::prelude::*;
use spatie_temporary_directory::TemporaryDirectory;

const ENFORCING: &str = "content-security-policy";
const REPORT_ONLY: &str = "content-security-policy-report-only";
const URL: &str = "http://127.0.0.1:8000";
const REPORT_URL: &str = "http://127.0.0.1:8000/csp-report";
const ADMIN_API: &str = "/api/v1/admin/users";

fn configured(envs: &[(&str, &str)]) -> laravel::foundation::ApplicationBuilder {
    app::testing::configure()
        .with_envs([("APP_URL", URL), ("CSP_ENABLED", "true")])
        .with_envs(envs.iter().copied())
        .with_routing(|routing, _| {
            routing.routes(|route| {
                route.get("/csp-probe/plain", |_request: Request| async {
                    Response::new("plain").with_header("content-type", "text/plain")
                });
                route.get("/csp-probe/own", |_request: Request| async {
                    Response::new("own")
                        .with_header("content-type", "text/plain")
                        .with_header("content-security-policy", "default-src 'none'")
                });
            });
        })
}

fn csp_app() -> Application {
    configured(&[]).create()
}

fn disabled_app() -> Application {
    configured(&[("CSP_ENABLED", "false")]).create()
}

fn report_only_app() -> Application {
    configured(&[("CSP_REPORT_ONLY", "true")]).create()
}

fn limited_app() -> Application {
    configured(&[("CSP_REPORT_RATE_LIMIT_PER_MINUTE", "2")]).create()
}

fn custom_uri_app() -> Application {
    configured(&[("CSP_REPORT_URI", "https://reports.example.com/collect")]).create()
}

/// Holds the scratch base path of `hot_app` until the test drops it.
static HOT_DIR: Mutex<Option<TemporaryDirectory>> = Mutex::new(None);

/// The base path points at a scratch directory whose `public/hot` exists; the repository's
/// own `public/` is never touched.
fn hot_app() -> Application {
    let dir = temp_dir::scratch_in(&std::env::temp_dir()).expect("scratch dir");
    std::fs::create_dir_all(dir.path().join("public")).expect("public dir");
    std::fs::write(dir.path().join("public").join("hot"), "http://localhost:5173").expect("hot file");
    let base = dir.path().to_string_lossy().into_owned();
    *HOT_DIR.lock().unwrap() = Some(dir);
    configured(&[("APP_BASE_PATH", &base)]).create()
}

fn policy(response: &laravel::testing::TestResponse, header: &str) -> String {
    response
        .header(header)
        .unwrap_or_else(|| panic!("missing {header}"))
        .to_string()
}

/// The sources of one directive in a policy string.
fn directive<'a>(policy: &'a str, name: &str) -> &'a str {
    policy
        .split(';')
        .map(str::trim)
        .find(|part| part.split_whitespace().next() == Some(name))
        .unwrap_or_else(|| panic!("no {name} in `{policy}`"))
}

fn header_nonce(policy: &str) -> String {
    let section = directive(policy, "script-src");
    let start = section.find("'nonce-").expect("nonce in script-src") + "'nonce-".len();
    let end = section[start..].find('\'').expect("closing quote") + start;
    section[start..end].to_string()
}

#[laravel::test(app = csp_app)]
async fn login_page_carries_the_enforcing_header(app: Application) -> laravel::Result<()> {
    let response = app.get("/login").await;
    response.assert_successful();
    response.assert_header_present(ENFORCING);
    response.assert_header_missing(REPORT_ONLY);
    Ok(())
}

#[laravel::test(app = csp_app)]
async fn member_home_page_carries_the_enforcing_header(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let response = app.get("/").acting_as(&member).await;
    response.assert_successful();
    response.assert_header_present(ENFORCING);
    Ok(())
}

#[laravel::test(app = disabled_app)]
async fn disabled_csp_sends_no_header(app: Application) -> laravel::Result<()> {
    for path in ["/login", "/csp-probe/plain"] {
        let response = app.get(path).await;
        response.assert_successful();
        response.assert_header_missing(ENFORCING);
        response.assert_header_missing(REPORT_ONLY);
        response.assert_header_missing("reporting-endpoints");
    }
    Ok(())
}

#[laravel::test(app = report_only_app)]
async fn report_only_mode_sends_only_the_report_only_header(app: Application) -> laravel::Result<()> {
    let response = app.get("/login").await;
    response.assert_successful();
    response.assert_header_present(REPORT_ONLY);
    response.assert_header_missing(ENFORCING);
    let header = policy(&response, REPORT_ONLY);
    assert!(directive(&header, "script-src").contains("'nonce-"), "{header}");
    Ok(())
}

#[laravel::test(app = csp_app)]
async fn a_response_with_its_own_csp_header_keeps_it(app: Application) -> laravel::Result<()> {
    let response = app.get("/csp-probe/own").await;
    response.assert_successful();
    response.assert_header(ENFORCING, "default-src 'none'");
    response.assert_header_missing(REPORT_ONLY);
    Ok(())
}

#[laravel::test(app = csp_app)]
async fn api_json_responses_carry_the_header(app: Application) -> laravel::Result<()> {
    let guest = app.get(ADMIN_API).header("accept", "application/json").await;
    guest.assert_unauthorized();
    guest.assert_header_present(ENFORCING);

    let admin = User::factory().admin().create().await?;
    let ok = app
        .get(ADMIN_API)
        .header("accept", "application/json")
        .acting_as(&admin)
        .await;
    ok.assert_ok();
    assert!(ok.header("content-type").unwrap_or_default().contains("json"));
    ok.assert_header_present(ENFORCING);
    Ok(())
}

#[laravel::test(app = csp_app)]
async fn inertia_page_renders_nonce_tagged_vite_tags_and_data_page(app: Application) -> laravel::Result<()> {
    let response = app.get("/login").await;
    response.assert_successful();
    let nonce = header_nonce(&policy(&response, ENFORCING));
    let html = response.text();

    assert!(html.contains("data-page="), "Inertia data-page block missing");
    let tags: Vec<&str> = html
        .match_indices("<script")
        .chain(html.match_indices("<link"))
        .map(|(at, _)| &html[at..at + html[at..].find('>').expect("tag end") + 1])
        .collect();
    let vite: Vec<&&str> = tags
        .iter()
        .filter(|tag| tag.contains("/build/") || tag.contains("@vite") || tag.contains("type=\"module\""))
        .collect();
    assert!(!vite.is_empty(), "no Vite script/link tags rendered:\n{html}");
    let expected = format!("nonce=\"{nonce}\"");
    for tag in vite {
        assert!(tag.contains(&expected), "Vite tag without the header nonce: {tag}");
    }
    Ok(())
}

#[laravel::test(app = hot_app)]
async fn no_header_while_public_hot_exists(app: Application) -> laravel::Result<()> {
    let response = app.get("/csp-probe/plain").await;
    response.assert_successful();
    response.assert_header_missing(ENFORCING);
    response.assert_header_missing(REPORT_ONLY);
    drop(HOT_DIR.lock().unwrap().take());
    Ok(())
}

#[laravel::test(app = csp_app)]
async fn tokenless_report_post_returns_204_with_an_empty_body(app: Application) -> laravel::Result<()> {
    let response = app
        .post("/csp-report")
        .header("content-type", "application/csp-report")
        .body(r#"{"csp-report":{"blocked-uri":"inline","violated-directive":"script-src"}}"#)
        .await;
    response.assert_no_content();
    assert!(response.text().is_empty());
    Ok(())
}

#[laravel::test(app = limited_app)]
async fn report_requests_over_the_rate_limit_get_429(app: Application) -> laravel::Result<()> {
    let send = || {
        app.post("/csp-report")
            .header("content-type", "application/csp-report")
            .body(r#"{"csp-report":{}}"#)
    };
    send().await.assert_no_content();
    send().await.assert_no_content();
    send().await.assert_status(429);
    Ok(())
}

#[laravel::test(app = csp_app)]
async fn report_urls_default_to_app_url_csp_report(app: Application) -> laravel::Result<()> {
    let response = app.get("/login").await;
    let header = policy(&response, ENFORCING);
    assert_eq!(directive(&header, "report-uri"), format!("report-uri {REPORT_URL}"));
    assert!(
        directive(&header, "report-to").ends_with(csp::REPORT_ENDPOINT_NAME),
        "{header}"
    );
    response.assert_header(
        "reporting-endpoints",
        &format!("{}=\"{REPORT_URL}\"", csp::REPORT_ENDPOINT_NAME),
    );
    Ok(())
}

#[laravel::test(app = custom_uri_app)]
async fn report_uri_follows_csp_report_uri(app: Application) -> laravel::Result<()> {
    let response = app.get("/login").await;
    let header = policy(&response, ENFORCING);
    assert_eq!(
        directive(&header, "report-uri"),
        "report-uri https://reports.example.com/collect"
    );
    Ok(())
}

#[laravel::test(app = csp_app)]
async fn extra_sources_appear_in_the_policy(app: Application) -> laravel::Result<()> {
    let header = policy(&app.get("/login").await, ENFORCING);
    assert!(
        directive(&header, "style-src").contains("https://fonts.bunny.net"),
        "{header}"
    );
    assert!(
        directive(&header, "font-src").contains("https://fonts.bunny.net"),
        "{header}"
    );
    let img = directive(&header, "img-src");
    assert!(img.contains("blob:") && img.contains("data:"), "{header}");
    Ok(())
}
