//! Property test: the member login-history endpoint ignores `filter[user_id]` (Req 13.5).
//!
//! Mounts `routes::member::api` at `/api/v1` behind `JwtAuth` (the routes are not mounted globally
//! yet). Every case seeds attempts for the caller and for another user through `LoginAttemptRow`,
//! using the `user_type` the library stores (`type_name::<User>()`), then requests the history with
//! a generated `filter[user_id]`. Every returned row must belong to the caller, and every one of the
//! caller's rows must be returned. All cases share one rolled-back transaction.

use std::collections::BTreeSet;

use app::models::User;
use app::modules::suspicious_login::LoginAttemptRow;
use laravel::prelude::*;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 30;

#[derive(Debug, Clone)]
enum Supplied {
    Absent,
    Caller,
    Other,
    Garbage(String),
}

#[derive(Debug, Clone)]
struct Case {
    mine: u8,
    others: u8,
    supplied: Supplied,
}

fn case() -> impl Strategy<Value = Case> {
    (
        1u8..6,
        0u8..6,
        prop_oneof![
            Just(Supplied::Absent),
            Just(Supplied::Caller),
            Just(Supplied::Other),
            "[A-Za-z0-9_.,:*-]{0,12}".prop_map(Supplied::Garbage),
            Just(Supplied::Garbage("99999999999999999999".to_string())),
            Just(Supplied::Garbage("-1".to_string())),
        ],
    )
        .prop_map(|(mine, others, supplied)| Case { mine, others, supplied })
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

async fn seed(owner: &User, count: u8, tag: &str) -> laravel::Result<BTreeSet<String>> {
    let mut ids = BTreeSet::new();
    for n in 0..count {
        let id = format!("{tag}-{}-{n}", owner.id);
        LoginAttemptRow::create()
            .id(&id)
            .user_type(std::any::type_name::<User>())
            .user_id(Some(owner.id.to_string()))
            .identifier(Some(owner.username.clone()))
            .successful(n % 2 == 0)
            .blocked(false)
            .observed_at(1_700_000_000 + i64::from(n))
            .data("{}".to_string())
            .ip_address(Some("203.0.113.7".to_string()))
            .risk_score(Some(0))
            .await?;
        ids.insert(id);
    }
    Ok(ids)
}

async fn check(app: &Application, index: usize, c: &Case) -> laravel::Result<Result<(), String>> {
    let caller = User::factory().member().create().await?;
    let other = User::factory().member().create().await?;
    let tag = format!("c{index}");
    let mine = seed(&caller, c.mine, &tag).await?;
    seed(&other, c.others, &tag).await?;

    let uri = match &c.supplied {
        Supplied::Absent => "/api/v1/security/logins".to_string(),
        Supplied::Caller => format!("/api/v1/security/logins?filter[user_id]={}", caller.id),
        Supplied::Other => format!("/api/v1/security/logins?filter[user_id]={}", other.id),
        Supplied::Garbage(value) => format!("/api/v1/security/logins?filter[user_id]={value}"),
    };
    let response = app.get(&uri).acting_as(&caller).await;
    let status = response.status().as_u16();
    let json: serde_json::Value = response.json();
    if status != 200 {
        return Ok(Err(format!("{uri} answered {status}: {json}")));
    }
    let items = json["data"]["attempts"]["data"]
        .as_array()
        .ok_or_else(|| laravel::Error::msg(format!("no items array in {json}")))?;
    let mut returned = BTreeSet::new();
    for item in items {
        if item["user_id"].as_u64() != Some(caller.id) {
            return Ok(Err(format!("{uri} returned a row outside the caller's scope: {item}")));
        }
        returned.insert(item["id"].as_str().unwrap_or_default().to_string());
    }
    if returned != mine {
        return Ok(Err(format!(
            "{uri} returned {returned:?}, expected the caller's rows {mine:?}"
        )));
    }
    Ok(Ok(()))
}

// Feature: spatie-rust-libs-integration, Property 21: The member login-history endpoint ignores any supplied filter[user_id]
// **Validates: Requirements 13.5**
#[laravel::test(app = application)]
async fn member_history_ignores_user_id_filter(app: Application) -> laravel::Result<()> {
    for (n, c) in cases().iter().enumerate() {
        if let Err(message) = check(&app, n, c).await? {
            panic!("case {n} failed: {message}\ncase: {c:#?}");
        }
    }
    Ok(())
}
