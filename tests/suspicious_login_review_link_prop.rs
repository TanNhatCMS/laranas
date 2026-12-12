//! Property test: the signed review link is valid only for the attempt and lifetime it was issued
//! for (Req 7.9, 7.10, 7.13, 7.14).
//!
//! Time boundaries are checked at the `UrlSigning` level with `with_clock`, because the page handler
//! signs with the real clock. Request cases use the real route table, where `/security/logins` sits behind `Authenticate`, and
//! read the Inertia props: fresh links highlight the attempt, expired or tampered links answer 200
//! without `highlight_attempt`.

use app::models::User;
use app::modules::suspicious_login::mail::review_link;
use app::modules::url_signing::{UrlSigning, UrlSigningConfig};
use laravel::prelude::*;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 40;

#[derive(Debug, Clone)]
struct Case {
    attempt: String,
    other_attempt: String,
    lifetime: i64,
    now: i64,
    host: String,
}

fn case() -> impl Strategy<Value = Case> {
    (
        "[a-zA-Z0-9_-]{1,36}",
        "[a-zA-Z0-9_-]{1,36}",
        1i64..=31_536_000,
        1_000_000_000i64..=4_000_000_000,
        "[a-z]{3,10}",
    )
        .prop_map(|(attempt, other_attempt, lifetime, now, host)| Case {
            other_attempt: if other_attempt == attempt {
                format!("{other_attempt}x")
            } else {
                other_attempt
            },
            attempt,
            lifetime,
            now,
            host,
        })
}

fn cases() -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = case();
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> Application {
    app::testing::create()
}

fn signer_at(now: i64) -> UrlSigning {
    let config = laravel::config();
    let config = config.section::<UrlSigningConfig>();
    UrlSigning::new(&config.key, &config.app_url)
        .expect("signer")
        .with_clock(move || now)
}

fn replace_attempt(link: &str, new: &str, old: &str) -> String {
    link.replacen(&format!("attempt={old}"), &format!("attempt={new}"), 1)
}

fn tamper_signature(link: &str) -> String {
    let marker = "signature=";
    let start = link.find(marker).expect("signature") + marker.len();
    let original = link[start..].chars().next().expect("non-empty signature");
    let replacement = if original == 'a' { 'b' } else { 'a' };
    format!(
        "{}{replacement}{}",
        &link[..start],
        &link[start + original.len_utf8()..]
    )
}

/// `/path?query` of an absolute link.
fn request_target(link: &str) -> String {
    let rest = &link[link.find("://").expect("absolute") + 3..];
    rest[rest.find('/').expect("path")..].to_string()
}

fn library_level(c: &Case) -> Result<(), String> {
    let link = review_link(&signer_at(c.now), &c.attempt, c.lifetime).ok_or("link not signed")?;
    if !link.contains(&format!("attempt={}", c.attempt)) {
        return Err(format!("link lacks the attempt id: {link}"));
    }
    if !signer_at(c.now).validate(&link) {
        return Err(format!("fresh link invalid: {link}"));
    }
    if !signer_at(c.now + c.lifetime).validate(&link) {
        return Err(format!("invalid at expiry second: {link}"));
    }
    if signer_at(c.now + c.lifetime + 1).validate(&link) {
        return Err(format!("valid one second after expiry: {link}"));
    }
    let other = replace_attempt(&link, &c.other_attempt, &c.attempt);
    if signer_at(c.now).validate(&other) {
        return Err(format!("changed attempt id accepted: {other}"));
    }
    if signer_at(c.now).validate(&tamper_signature(&link)) {
        return Err(format!("changed signature accepted: {link}"));
    }
    let foreign = link.replacen("://localhost", &format!("://{}.evil.test", c.host), 1);
    if foreign == link || signer_at(c.now).validate(&foreign) {
        return Err(format!("changed host accepted: {foreign}"));
    }
    Ok(())
}

async fn get(app: &Application, user: &User, link: &str) -> Result<laravel::testing::TestResponse, String> {
    let target = request_target(link);
    let response = app.get(&target).acting_as(user).await;
    match response.status().as_u16() {
        200 => Ok(response),
        status => Err(format!("{target} answered {status}")),
    }
}

async fn request_level(app: &Application, user: &User, c: &Case) -> Result<(), String> {
    // Fresh link: the highlighted attempt equals the issued one.
    let now = jiff_now();
    let link = review_link(&signer_at(now), &c.attempt, c.lifetime).ok_or("link not signed")?;
    get(app, user, &link)
        .await?
        .assert_inertia()
        .equals("highlight_attempt", c.attempt.as_str());

    // Expired (issued in the past, lifetime elapsed), changed attempt, changed signature, unsigned.
    let expired = review_link(&signer_at(now - c.lifetime - 10), &c.attempt, c.lifetime).ok_or("not signed")?;
    let rejected = [
        expired,
        replace_attempt(&link, &c.other_attempt, &c.attempt),
        tamper_signature(&link),
        format!("http://localhost/security/logins?attempt={}", c.attempt),
    ];
    for bad in rejected {
        get(app, user, &bad)
            .await?
            .assert_inertia()
            .missing("highlight_attempt");
    }
    Ok(())
}

fn jiff_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_secs() as i64
}

// Feature: spatie-rust-libs-integration, Property 27: The signed review link is valid for the attempt and lifetime it was issued for
// **Validates: Requirements 7.9, 7.10, 7.13, 7.14**
#[laravel::test(app = application)]
async fn review_link_is_bound_to_attempt_and_lifetime(app: Application) -> laravel::Result<()> {
    let user = User::factory().member().create().await?;
    for (n, c) in cases().iter().enumerate() {
        if let Err(message) = library_level(c) {
            panic!("case {n} (signing level) failed: {message}\ncase: {c:#?}");
        }
        if let Err(message) = request_level(&app, &user, c).await {
            panic!("case {n} (request level) failed: {message}\ncase: {c:#?}");
        }
    }
    Ok(())
}
