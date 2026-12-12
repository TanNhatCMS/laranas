//! Feature: laranas-feature-proposals, Property 45: a `role` outside
//! `{member, manager, admin}` is always rejected and changes no data.
//!
//! **Validates: Requirements 17.7**
//!
//! Calls the real `POST /api/v1/admin/users/set-role` handler as an admin
//! against an in-process SQLite database migrated with the application's
//! migrations. Users get their roles through `permissions::assign_role`.

use app::models::User;
use app::services::{messages, permissions};
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use serde_json::{Value, json};

const CASES: u32 = 100;
const PATH: &str = "/api/v1/admin/users/set-role";

#[derive(Debug, Clone)]
enum Payload {
    Text(String),
    Missing,
    Null,
    Number(i64),
    Bool(bool),
}

#[derive(Debug, Clone)]
struct Case {
    initial: &'static str,
    payload: Payload,
}

fn invalid_text() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => ".{0,24}",
        2 => prop_oneof![
            Just("Admin".to_string()),
            Just("ADMIN".to_string()),
            Just("Manager".to_string()),
            Just("admin,manager".to_string()),
            Just("superadmin".to_string()),
            Just("Folder.1.admin".to_string()),
            Just(String::new()),
        ],
    ]
    // The framework trims string input, so padded valid roles are valid.
    .prop_filter("must be outside the valid set", |s| {
        !matches!(s.trim(), "member" | "manager" | "admin")
    })
}

fn case() -> impl Strategy<Value = Case> {
    (
        prop_oneof![Just("member"), Just("manager"), Just("admin")],
        prop_oneof![
            8 => invalid_text().prop_map(Payload::Text),
            1 => Just(Payload::Missing),
            1 => Just(Payload::Null),
            1 => any::<i64>().prop_map(Payload::Number),
            1 => any::<bool>().prop_map(Payload::Bool),
        ],
    )
        .prop_map(|(initial, payload)| Case { initial, payload })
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

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/set-role-invalid");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "set-role-invalid-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Role', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id");
    Ok(User::find(id).await?.expect("user"))
}

async fn sorted_roles(user_id: u64) -> Result<Vec<String>, String> {
    let mut names = permissions::role_names(user_id).await.map_err(|e| format!("{e:?}"))?;
    names.sort();
    Ok(names)
}

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let admin = insert_user().await.map_err(e)?;
    permissions::assign_role(admin.id, "admin").await.map_err(e)?;
    let target = insert_user().await.map_err(e)?;
    if c.initial != "member" {
        permissions::assign_role(target.id, c.initial).await.map_err(e)?;
    }

    let target_before = sorted_roles(target.id).await?;
    let admin_before = sorted_roles(admin.id).await?;

    let mut body = json!({ "user_id": target.id });
    match &c.payload {
        Payload::Text(s) => body["role"] = json!(s),
        Payload::Missing => {}
        Payload::Null => body["role"] = Value::Null,
        Payload::Number(n) => body["role"] = json!(n),
        Payload::Bool(b) => body["role"] = json!(b),
    }
    let response = app.post(PATH).acting_as(&admin).json(body).await;
    let status = response.status().as_u16();
    let json: Value = response.json();

    if status != 400 {
        return Err(format!("got status {status}, expected 400 ({json})"));
    }
    if json["success"] != json!(false) || json["message"] != json!(messages::invalid_role()) {
        return Err(format!("unexpected 400 body: {json}"));
    }
    if sorted_roles(target.id).await? != target_before {
        return Err("target roles changed".into());
    }
    if sorted_roles(admin.id).await? != admin_before {
        return Err("admin roles changed".into());
    }
    Ok(())
}

// Feature: laranas-feature-proposals, Property 45: invalid role is rejected
#[test]
fn invalid_role_is_rejected_without_changing_data() {
    let cases = cases();
    let app = application();
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(&handle, c).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
