//! Property test: login-attempt audit entries never hold row data or IP addresses (Req 13.9).
//!
//! Mounts `routes::manager::api` behind `require_manager_or_admin` and `routes::admin::api` behind
//! `require_admin` (the routes are not mounted globally yet). Every case seeds attempt rows with
//! generated IPs, `data` and fingerprints, reads both endpoints with generated filters, and checks
//! that each successful read wrote exactly one `login_attempts_viewed` entry whose properties are
//! only `{route, filters}`. All cases share one rolled-back transaction.

use app::models::User;
use app::modules::suspicious_login::LoginAttemptRow;
use app::services::activity_log::{ActivityFilter, ActivityLogService};
use laravel::prelude::*;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use serde_json::Value;

const CASES: u32 = 30;
const ACTION: &str = "login_attempts_viewed";

#[derive(Debug, Clone)]
struct Case {
    rows: Vec<(u8, u8, i32, bool)>,
    filters: Vec<String>,
}

fn filter() -> impl Strategy<Value = String> {
    prop_oneof![
        any::<bool>().prop_map(|b| format!("filter[blocked]={b}")),
        (1u32..100_000).prop_map(|n| format!("filter[user_id]={n}")),
        (0i32..100).prop_map(|n| format!("filter[score]=%3E%3D{n}")),
        (0i32..100).prop_map(|n| format!("filter[score]=%3C{n}")),
    ]
}

fn case() -> impl Strategy<Value = Case> {
    (
        prop::collection::vec((any::<u8>(), any::<u8>(), 0i32..100, any::<bool>()), 0..8),
        prop::collection::vec(filter(), 0..3),
    )
        .prop_map(|(rows, filters)| Case { rows, filters })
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
    app::testing::configure().create()
}

/// IPs are 198.51.100.x / 2001:db8::x, never produced by the filters.
fn ip(a: u8, b: u8) -> String {
    if a.is_multiple_of(2) {
        format!("198.51.100.{b}")
    } else {
        format!("2001:db8::{b:x}")
    }
}

async fn check(app: &Application, index: usize, c: &Case) -> laravel::Result<Result<(), String>> {
    let manager_user = User::factory().manager().create().await?;
    let admin_user = User::factory().admin().create().await?;
    let mut secrets = vec![
        "ROWDATA".to_string(),
        "fingerprint".to_string(),
        "ip_address".to_string(),
    ];
    for (n, (a, b, score, blocked)) in c.rows.iter().enumerate() {
        let address = ip(*a, *b);
        let data = format!(r#"{{"ip":"{address}","fingerprint":"fp-{index}-{n}","note":"ROWDATA-{index}-{n}"}}"#);
        LoginAttemptRow::create()
            .id(format!("audit-{index}-{n}"))
            .user_type(std::any::type_name::<User>())
            .user_id(Some(admin_user.id.to_string()))
            .identifier(Some(format!("ident-{index}-{n}")))
            .successful(false)
            .blocked(*blocked)
            .observed_at(1_700_000_000 + n as i64)
            .data(data)
            .ip_address(Some(address.clone()))
            .risk_score(Some(*score))
            .await?;
        secrets.push(address);
        secrets.push(format!("fp-{index}-{n}"));
        secrets.push(format!("ident-{index}-{n}"));
    }

    let query = if c.filters.is_empty() {
        String::new()
    } else {
        format!("?{}", c.filters.join("&"))
    };
    for (path, user) in [
        ("/api/v1/manager/login-attempts", &manager_user),
        ("/api/v1/admin/login-attempts", &admin_user),
    ] {
        let uri = format!("{path}{query}");
        let status = app.get(&uri).acting_as(user).await.status().as_u16();
        let filter = ActivityFilter {
            actor_id: Some(user.id),
            action: Some(ACTION.to_string()),
            ..ActivityFilter::default()
        };
        let entries = ActivityLogService::query(&filter, 1, 200).await?.entries;
        if status != 200 {
            if !entries.is_empty() {
                return Ok(Err(format!(
                    "{uri} answered {status} but wrote {} entries",
                    entries.len()
                )));
            }
            continue;
        }
        if entries.len() != 1 {
            return Ok(Err(format!("{uri} wrote {} entries, expected 1", entries.len())));
        }
        let entry = &entries[0];
        let Some(Value::Object(props)) = entry.properties.as_ref() else {
            return Ok(Err(format!(
                "{uri}: properties are not an object: {:?}",
                entry.properties
            )));
        };
        let mut keys: Vec<&str> = props.keys().map(String::as_str).collect();
        keys.sort_unstable();
        if keys != ["filters", "route"] {
            return Ok(Err(format!("{uri}: property keys are {keys:?}")));
        }
        if props["route"] != path || !props["filters"].is_object() {
            return Ok(Err(format!("{uri}: unexpected route/filters: {props:?}")));
        }
        let rendered = Value::Object(props.clone()).to_string();
        if let Some(leak) = secrets.iter().find(|s| rendered.contains(s.as_str())) {
            return Ok(Err(format!("{uri}: properties leak {leak:?}: {rendered}")));
        }
        if entry.subject_id.as_deref() != Some(user.id.to_string().as_str()) {
            return Ok(Err(format!("{uri}: subject is {:?}", entry.subject_id)));
        }
    }
    Ok(Ok(()))
}

// Feature: spatie-rust-libs-integration, Property 22: Login-attempt audit entries never contain row data or IP addresses
// **Validates: Requirements 13.9**
#[laravel::test(app = application)]
async fn audit_entries_hold_only_route_and_filters(app: Application) -> laravel::Result<()> {
    for (n, c) in cases().iter().enumerate() {
        if let Err(message) = check(&app, n, c).await? {
            panic!("case {n} failed: {message}\ncase: {c:#?}");
        }
    }
    Ok(())
}
