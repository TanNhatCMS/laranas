//! Unit tests for the `suspicious_login` module (Req 3.13, 3.14, 3.17, 7.9, 7.10, 13.10).
//!
//! The login route comes from the app itself (`POST /api/v1/auth/login`). The module is only partly
//! wired globally (tasks 11.1/11.2), so the test application applies `suspicious_login::configure`,
//! registers `suspicious_login::schedule` and mounts the member, manager and admin routes itself.
//! `testing::configure()` sets geolocation `null` and block-on-high on.
//!
//! Scores of the default policy used below: new device 25, new IP 10, 5 failed attempts 30, user
//! agent of an automated client 20; medium from 40, high from 70.

use std::collections::{BTreeSet, HashSet};

use app::models::User;
use app::modules::suspicious_login::mail::ReviewMail;
use app::modules::suspicious_login::{self, LoginAttemptRow};
use app::modules::url_signing::{UrlSigning, UrlSigningConfig};
use app::services::activity_log::{ActivityFilter, ActivityLogService};
use laravel::http::client;
use laravel::mail;
use laravel::model::create;
use laravel::prelude::*;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use spatie_suspicious_login::AttemptModel;

const COOKIE: &str = "suspicious_login_device";
const BROWSER: &str = "Mozilla Chrome/141.0 Safari/537.36";
const AUTOMATED: &str = "curl/8.5.0";
const PASSWORD: &str = "password";

fn build(max_failed: &'static str) -> Application {
    app::testing::configure()
        .with_envs([("LOGIN_MAX_FAILED_ATTEMPTS_PER_MINUTE", max_failed)])
        .with_schedule(suspicious_login::schedule)
        .create()
}

fn application() -> Application {
    build("100")
}

fn limited_application() -> Application {
    build("2")
}

async fn account(username: &str) -> laravel::Result<User> {
    create!(User {
        name: "Login Test",
        username: username,
        password: PASSWORD,
    })
    .await
}

async fn login(
    app: &Application,
    username: &str,
    password: &str,
    ip: [u8; 4],
    agent: &str,
    cookie: Option<&str>,
) -> TestResponse {
    let mut request = app
        .post("/api/v1/auth/login")
        .with_ip(ip)
        .header("user-agent", agent)
        .json(json!({ "username": username, "password": password }));
    if let Some(cookie) = cookie {
        request = request.cookie(COOKIE, cookie);
    }
    request.await
}

async fn success_rows(user: &User) -> laravel::Result<Vec<LoginAttemptRow>> {
    LoginAttemptRow::query()
        .filter(LoginAttemptRow::user_id.eq(user.id.to_string()))
        .get()
        .await
}

/// The one success row of `user` that is not in `seen` yet.
async fn next_row(user: &User, seen: &mut HashSet<String>) -> laravel::Result<LoginAttemptRow> {
    let fresh: Vec<LoginAttemptRow> = success_rows(user)
        .await?
        .into_iter()
        .filter(|row| !seen.contains(&row.id))
        .collect();
    assert_eq!(fresh.len(), 1, "expected exactly one new attempt row");
    let row = fresh.into_iter().next().expect("one row");
    seen.insert(row.id.clone());
    Ok(row)
}

fn has_reason(row: &LoginAttemptRow, check: &str) -> bool {
    row.attempt()
        .expect("stored attempt decodes")
        .reasons
        .iter()
        .any(|reason| reason.check == check)
}

async fn refresh_token_count(user: &User) -> laravel::Result<u64> {
    laravel::db::table("refresh_tokens")
        .filter(laravel::db::col("user_id").eq(user.id))
        .count()
        .await
}

/// One familiar login, five rejected passwords from `rejected_ip`, then the next login is at
/// `rejected_ip` without a device cookie (new device + new IP + failed attempts = 65).
/// Five rejected logins for `user`, then the caller logs in from `next_ip`.
/// laravel-rust (>= 0.6) allows five password checks per minute for each login and IPv4 address,
/// so the failures come from a neighbouring address; the library counts them per user anyway.
async fn history_with_failures(app: &Application, user: &User, next_ip: [u8; 4]) {
    login(app, &user.username, PASSWORD, [198, 51, 100, 10], BROWSER, None)
        .await
        .assert_ok();
    let [a, b, c, d] = next_ip;
    let rejected_ip = [a, b, c, d.wrapping_add(100)];
    for _ in 0..5 {
        login(app, &user.username, "wrong-password", rejected_ip, BROWSER, None)
            .await
            .assert_unauthorized();
    }
}

#[laravel::test(app = application)]
async fn first_login_is_familiar_and_a_new_device_scores_higher(app: Application) -> laravel::Result<()> {
    let user = account("sl-score").await?;
    let ip = [198, 51, 100, 11];
    let mut seen = HashSet::new();

    let first = login(&app, &user.username, PASSWORD, ip, BROWSER, None).await;
    first.assert_ok();
    let device = first.cookie(COOKIE).expect("device cookie is issued");
    let first_row = next_row(&user, &mut seen).await?;

    login(&app, &user.username, PASSWORD, ip, BROWSER, Some(&device))
        .await
        .assert_ok();
    let familiar_row = next_row(&user, &mut seen).await?;

    login(&app, &user.username, PASSWORD, ip, BROWSER, None)
        .await
        .assert_ok();
    let new_device_row = next_row(&user, &mut seen).await?;

    assert_eq!(first_row.risk_score, Some(0));
    assert_eq!(familiar_row.risk_score, Some(0));
    assert!(!has_reason(&familiar_row, "NewDevice"));
    assert!(has_reason(&new_device_row, "NewDevice"));
    assert!(new_device_row.risk_score > first_row.risk_score);
    Ok(())
}

#[laravel::test(app = application)]
async fn blocked_login_leaves_no_session_and_no_tokens(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    let user = account("sl-blocked@example.test").await?;
    history_with_failures(&app, &user, [203, 0, 113, 20]).await;
    let tokens_before = refresh_token_count(&user).await?;

    let response = login(&app, &user.username, PASSWORD, [203, 0, 113, 20], AUTOMATED, None).await;

    response.assert_status(403).assert_guest();
    let body: Value = response.json();
    assert_eq!(body["success"], false);
    assert!(body["data"].is_null(), "blocked login must not return data: {body}");
    assert!(!body.to_string().contains("access_token"));
    assert!(!body.to_string().contains("refresh_token"));
    assert_eq!(refresh_token_count(&user).await?, tokens_before);
    let blocked: Vec<_> = success_rows(&user)
        .await?
        .into_iter()
        .filter(|row| row.blocked)
        .collect();
    assert_eq!(blocked.len(), 1);
    assert!(blocked[0].risk_score >= Some(70));
    Ok(())
}

#[laravel::test(app = application)]
async fn rejected_credentials_keep_the_401(app: Application) -> laravel::Result<()> {
    let user = account("sl-rejected").await?;

    login(
        &app,
        &user.username,
        "wrong-password",
        [198, 51, 100, 12],
        BROWSER,
        None,
    )
    .await
    .assert_unauthorized()
    .assert_json(json!({ "success": false }))
    .assert_guest();
    login(&app, "sl-nobody", PASSWORD, [198, 51, 100, 12], BROWSER, None)
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test(app = limited_application)]
async fn too_many_rejected_logins_return_429(app: Application) -> laravel::Result<()> {
    let user = account("sl-limited").await?;
    let mut statuses = Vec::new();
    for _ in 0..6 {
        let status = login(
            &app,
            &user.username,
            "wrong-password",
            [198, 51, 100, 13],
            BROWSER,
            None,
        )
        .await
        .status()
        .as_u16();
        statuses.push(status);
        if status == 429 {
            break;
        }
    }

    assert_eq!(statuses.first(), Some(&401), "statuses: {statuses:?}");
    assert_eq!(statuses.last(), Some(&429), "statuses: {statuses:?}");
    assert!(statuses[..statuses.len() - 1].iter().all(|status| *status == 401));
    Ok(())
}

#[laravel::test(app = application)]
async fn framework_login_throttle_answers_429_even_with_a_higher_configured_limit(
    app: Application,
) -> laravel::Result<()> {
    // `application()` allows 100 failures, but laravel-rust stops the sixth password check.
    let user = account("sl-framework-throttle").await?;
    let ip = [198, 51, 100, 14];
    for _ in 0..5 {
        login(&app, &user.username, "wrong-password", ip, BROWSER, None)
            .await
            .assert_unauthorized();
    }

    let response = login(&app, &user.username, PASSWORD, ip, BROWSER, None).await;

    response.assert_status(429).assert_guest();
    let body: Value = response.json();
    assert_eq!(body["success"], false);
    assert!(!body.to_string().contains("access_token"));
    Ok(())
}

#[laravel::test(app = application)]
async fn geolocation_null_sends_no_request(app: Application) -> laravel::Result<()> {
    let http = client::fake().prevent_stray_requests();
    let user = account("sl-geo").await?;

    login(&app, &user.username, PASSWORD, [81, 82, 83, 84], BROWSER, None)
        .await
        .assert_ok();

    http.assert_nothing_sent();
    let rows = success_rows(&user).await?;
    assert_eq!(rows.len(), 1);
    assert!(rows[0].attempt()?.location.is_none());
    Ok(())
}

#[laravel::test(app = application)]
async fn prune_is_scheduled(app: Application) -> laravel::Result<()> {
    // The global schedule does not register it yet (task 11.2); the test app calls `schedule()` itself.
    app.command("schedule:list")
        .await
        .assert_successful()
        .assert_output_contains("suspicious-login:prune");
    Ok(())
}

async fn seed_attempt(owner: &User, id: &str, blocked: bool) -> laravel::Result<()> {
    LoginAttemptRow::create()
        .id(id)
        .user_type(std::any::type_name::<User>())
        .user_id(Some(owner.id.to_string()))
        .identifier(Some(owner.username.clone()))
        .successful(true)
        .blocked(blocked)
        .observed_at(1_700_000_000)
        .data("{}".to_string())
        .ip_address(Some("203.0.113.7".to_string()))
        .risk_score(Some(10))
        .await?;
    Ok(())
}

fn listed_ids(response: &TestResponse) -> BTreeSet<String> {
    let json: Value = response.json();
    json["data"]["attempts"]["data"]
        .as_array()
        .unwrap_or_else(|| panic!("no items array in {json}"))
        .iter()
        .map(|item| item["id"].as_str().expect("id").to_string())
        .collect()
}

#[laravel::test(app = application)]
async fn member_sees_only_own_rows(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let other = User::factory().member().create().await?;
    seed_attempt(&member, "own-1", false).await?;
    seed_attempt(&member, "own-2", true).await?;
    seed_attempt(&other, "foreign-1", false).await?;

    let response = app.get("/api/v1/security/logins").acting_as(&member).await;

    response.assert_ok();
    assert_eq!(
        listed_ids(&response),
        BTreeSet::from(["own-1".to_string(), "own-2".to_string()])
    );
    Ok(())
}

#[laravel::test(app = application)]
async fn manager_gets_403_on_admin_attempts_and_member_on_manager_attempts(app: Application) -> laravel::Result<()> {
    let manager = User::factory().manager().create().await?;
    let member = User::factory().member().create().await?;
    seed_attempt(&member, "any-1", false).await?;

    app.get("/api/v1/admin/login-attempts")
        .acting_as(&manager)
        .await
        .assert_forbidden();
    app.get("/api/v1/admin/login-attempts?filter[blocked]=true")
        .acting_as(&manager)
        .await
        .assert_forbidden();
    app.get("/api/v1/manager/login-attempts")
        .acting_as(&member)
        .await
        .assert_forbidden();
    app.get("/api/v1/manager/login-attempts")
        .acting_as(&manager)
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test(app = application)]
async fn admin_blocked_filter_returns_only_blocked_rows(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let member = User::factory().member().create().await?;
    seed_attempt(&member, "ok-1", false).await?;
    seed_attempt(&member, "ok-2", false).await?;
    seed_attempt(&member, "blocked-1", true).await?;
    seed_attempt(&member, "blocked-2", true).await?;

    let response = app
        .get("/api/v1/admin/login-attempts?filter[blocked]=true")
        .acting_as(&admin)
        .await;

    response.assert_ok();
    assert_eq!(
        listed_ids(&response),
        BTreeSet::from(["blocked-1".to_string(), "blocked-2".to_string()])
    );
    Ok(())
}

async fn suspicious_entries(user: &User) -> laravel::Result<Vec<app::services::activity_log::ActivityEntry>> {
    let filter = ActivityFilter {
        actor_id: Some(user.id),
        action: Some("suspicious_login".to_string()),
        ..ActivityFilter::default()
    };
    Ok(ActivityLogService::query(&filter, 1, 50).await?.entries)
}

#[laravel::test(app = application)]
async fn login_raising_both_events_leaves_one_activity_entry(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    let user = account("sl-audit@example.test").await?;
    history_with_failures(&app, &user, [203, 0, 113, 21]).await;
    assert!(
        suspicious_entries(&user).await?.is_empty(),
        "familiar and rejected logins write no entry"
    );

    login(&app, &user.username, PASSWORD, [203, 0, 113, 21], AUTOMATED, None)
        .await
        .assert_status(403);

    let entries = suspicious_entries(&user).await?;
    assert_eq!(entries.len(), 1);
    let properties = entries[0].properties.as_ref().expect("properties");
    assert_eq!(properties["blocked"], true);
    assert_eq!(properties["detected"]["risk_level"], "high");
    assert!(properties["detected"]["risk_score"].as_u64() >= Some(70));
    assert!(
        properties["detected"]["reasons"]
            .as_array()
            .is_some_and(|reasons| !reasons.is_empty())
    );
    assert!(properties["attempt_id"].is_string());
    Ok(())
}

fn review_url(text: &str) -> String {
    text.lines()
        .find_map(|line| line.strip_prefix("Review this login: "))
        .unwrap_or_else(|| panic!("no review link in mail: {text}"))
        .trim()
        .to_string()
}

fn request_target(link: &str) -> String {
    let rest = &link[link.find("://").expect("absolute link") + 3..];
    rest[rest.find('/').expect("path")..].to_string()
}

fn signer_at(now: i64) -> UrlSigning {
    let config = laravel::config();
    let config = config.section::<UrlSigningConfig>();
    UrlSigning::new(&config.key, &config.app_url)
        .expect("signer")
        .with_clock(move || now)
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_secs() as i64
}

#[laravel::test(app = application)]
async fn warning_mail_carries_a_signed_review_link_and_the_page_highlights_only_valid_links(
    app: Application,
) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = account("sl-review@example.test").await?;
    history_with_failures(&app, &user, [203, 0, 113, 22]).await;

    // New device + new IP + 5 failed attempts = 65: medium, so the login succeeds and the mail goes out.
    login(&app, &user.username, PASSWORD, [203, 0, 113, 22], BROWSER, None)
        .await
        .assert_ok();

    let queued = mail.queued::<ReviewMail>();
    assert_eq!(queued.len(), 1);
    let attempt_id = queued[0].mailable().attempt.id.clone();
    let link = review_url(queued[0].text().expect("plain text body"));
    assert!(link.contains(&format!("attempt={attempt_id}")));
    assert!(
        signer_at(now()).validate(&link),
        "the mail link must pass UrlSigning: {link}"
    );

    app.get(request_target(&link))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("highlight_attempt", attempt_id.as_str());

    // Expired: signed in the past with a short lifetime.
    let base = format!(
        "{}/security/logins?attempt={attempt_id}",
        laravel::config()
            .section::<UrlSigningConfig>()
            .app_url
            .trim_end_matches('/')
    );
    let expired = signer_at(now() - 10_000).sign(&base, 60).expect("signed");
    // Tampered attempt id and tampered signature.
    let other_attempt = link.replacen(&format!("attempt={attempt_id}"), "attempt=another-attempt", 1);
    let marker = "signature=";
    let start = link.find(marker).expect("signature") + marker.len();
    let first = link[start..].chars().next().expect("signature char");
    let swapped = if first == 'a' { 'b' } else { 'a' };
    let bad_signature = format!("{}{swapped}{}", &link[..start], &link[start + first.len_utf8()..]);

    for bad in [expired, other_attempt, bad_signature] {
        app.get(request_target(&bad))
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_inertia()
            .missing("highlight_attempt");
    }
    Ok(())
}

#[laravel::test(app = application)]
async fn high_risk_warning_mail_also_carries_the_review_link(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = account("sl-high@example.test").await?;
    history_with_failures(&app, &user, [203, 0, 113, 23]).await;

    login(&app, &user.username, PASSWORD, [203, 0, 113, 23], AUTOMATED, None)
        .await
        .assert_status(403);

    let queued = mail.queued::<ReviewMail>();
    assert_eq!(queued.len(), 1, "the warning is sent before the block");
    let link = review_url(queued[0].text().expect("plain text body"));
    assert!(signer_at(now()).validate(&link));
    Ok(())
}

#[laravel::test(app = application)]
async fn blank_or_control_character_identifier_returns_401_and_records_nothing(
    app: Application,
) -> laravel::Result<()> {
    for identifier in ["", "   ", "\u{7}", "\t\n\r", "\u{0}\u{1b} \u{7f}"] {
        login(&app, identifier, PASSWORD, [198, 51, 100, 14], BROWSER, None)
            .await
            .assert_unauthorized();
    }

    assert_eq!(LoginAttemptRow::query().count().await?, 0);
    Ok(())
}
