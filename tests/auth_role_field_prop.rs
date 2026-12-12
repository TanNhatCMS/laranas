//! Feature: laranas-feature-proposals, Property 46: the `role` of the
//! `register`/`login`/`refresh` responses equals `RolePolicy::role_of` at
//! request time, the other fields keep their values, and a role change is
//! visible on the user's next request without a new token.
//!
//! **Validates: Requirements 17.11, 17.12**
//!
//! Drives the real auth handlers and `POST /api/v1/admin/users/set-role`
//! against an in-process SQLite database migrated with the application's
//! migrations.

use app::http::serialize;
use app::models::User;
use app::services::role_policy::RolePolicy;
use app::services::{jwt, permissions};
use base64::Engine as _;
use laravel::model::create;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use serde_json::{Value, json};

const CASES: u32 = 30;
const ACCESS_TTL_SECS: u64 = 1440 * 60;
const PASSWORD: &str = "secret-pass";

#[derive(Debug, Clone)]
struct Case {
    /// Role set right after registration, before the first login.
    at_login: &'static str,
    /// Role set after login, before the refresh and the follow-up request.
    at_refresh: &'static str,
    /// Name and username seeds, unique per case.
    seed: u128,
}

fn role() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("member"), Just("manager"), Just("admin")]
}

fn case() -> impl Strategy<Value = Case> {
    (role(), role(), any::<u128>()).prop_map(|(at_login, at_refresh, seed)| Case {
        at_login,
        at_refresh,
        seed,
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

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/auth-role-field");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "auth-role-field-test-secret-0123456789"),
        ])
        .create()
}

/// Letters only (the name rule), unique per case.
fn name_for(seed: u128) -> String {
    format!("{seed:032x}")
        .chars()
        .map(|c| (b'a' + c.to_digit(16).unwrap_or(0) as u8) as char)
        .collect()
}

fn username_for(seed: u128) -> String {
    format!("u{:031x}", seed >> 4)
}

fn payload(token: &str) -> Value {
    let part = token.split('.').nth(1).expect("jwt payload");
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(part)
        .expect("base64url");
    serde_json::from_slice(&bytes).expect("json")
}

/// The response must carry `role` = `role_of(user)` and keep every other
/// field of the pair envelope.
async fn check_envelope(body: &Value, user_id: u64, expected_role: &str, step: &str) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let current = RolePolicy::role_of(user_id).await.map_err(e)?;
    if current.as_str() != expected_role {
        return Err(format!(
            "{step}: role_of is {}, expected {expected_role}",
            current.as_str()
        ));
    }
    if body["role"] != json!(expected_role) {
        return Err(format!("{step}: role is {}, expected {expected_role}", body["role"]));
    }
    if body["success"] != json!(true) || body["token_type"] != json!("bearer") {
        return Err(format!("{step}: success/token_type changed: {body}"));
    }
    if body["expires_in"] != json!(ACCESS_TTL_SECS) {
        return Err(format!("{step}: expires_in is {}", body["expires_in"]));
    }
    let fresh = User::find(user_id).await.map_err(e)?.expect("user");
    if body["data"]["user"] != serialize::user_json(&fresh) {
        return Err(format!("{step}: data.user changed: {}", body["data"]["user"]));
    }
    let (Some(access), Some(refresh)) = (body["access_token"].as_str(), body["refresh_token"].as_str()) else {
        return Err(format!("{step}: missing tokens"));
    };
    for (token, typ) in [(access, jwt::TOKEN_TYPE_ACCESS), (refresh, jwt::TOKEN_TYPE_REFRESH)] {
        let claims = payload(token);
        if claims["typ"] != json!(typ) || claims["sub"] != json!(user_id.to_string()) {
            return Err(format!("{step}: {typ} token claims changed: {claims}"));
        }
        if claims.get("role").is_some() {
            return Err(format!("{step}: role must not be embedded in the {typ} token"));
        }
    }
    Ok(())
}

async fn set_role(app: &Application, admin: &User, user_id: u64, role: &str) -> Result<(), String> {
    let response = app
        .post("/api/v1/admin/users/set-role")
        .acting_as(admin)
        .json(json!({ "user_id": user_id, "role": role }))
        .await;
    if response.status().as_u16() != 200 {
        return Err(format!("set-role {role}: status {}", response.status().as_u16()));
    }
    Ok(())
}

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let admin: User = create!(User {
        name: "Role Admin",
        username: format!("a{}", &uuid::Uuid::new_v4().simple().to_string()[..20]),
        password: PASSWORD,
    })
    .await
    .map_err(e)?;
    permissions::assign_role(admin.id, "admin").await.map_err(e)?;

    // register: a new user is a member.
    let username = username_for(c.seed);
    let response = app
        .post("/api/v1/auth/register")
        .acting_as(&admin)
        .json(json!({
            "name": name_for(c.seed),
            "username": username,
            "password": PASSWORD,
            "password_confirmation": PASSWORD,
        }))
        .await;
    if response.status().as_u16() != 201 {
        return Err(format!(
            "register: status {} {}",
            response.status().as_u16(),
            response.json()
        ));
    }
    let body: Value = response.json();
    let Some(user_id) = body["data"]["user"]["id"].as_u64() else {
        return Err(format!("register: no user id: {body}"));
    };
    check_envelope(&body, user_id, "member", "register").await?;

    // login reflects the role set before it.
    set_role(app, &admin, user_id, c.at_login).await?;
    let response = app
        .post("/api/v1/auth/login")
        .json(json!({ "username": username, "password": PASSWORD }))
        .await;
    if response.status().as_u16() != 200 {
        return Err(format!("login: status {}", response.status().as_u16()));
    }
    let login: Value = response.json();
    check_envelope(&login, user_id, c.at_login, "login").await?;

    // Role change without logging in again: refresh and an access-token
    // request both see the new role.
    set_role(app, &admin, user_id, c.at_refresh).await?;
    let access = login["access_token"].as_str().expect("access").to_string();
    let refresh_token = login["refresh_token"].as_str().expect("refresh").to_string();

    let status = app
        .post("/api/v1/admin/list-user")
        .token(&access)
        .json(json!({}))
        .await
        .status()
        .as_u16();
    let expected = if c.at_refresh == "admin" { 200 } else { 403 };
    if status != expected {
        return Err(format!(
            "old access token after change to {}: status {status}, expected {expected}",
            c.at_refresh
        ));
    }

    let response = app
        .post("/api/v1/auth/refresh")
        .token(&refresh_token)
        .json(json!({}))
        .await;
    if response.status().as_u16() != 200 {
        return Err(format!("refresh: status {}", response.status().as_u16()));
    }
    check_envelope(&response.json(), user_id, c.at_refresh, "refresh").await
}

// Feature: laranas-feature-proposals, Property 46: role field of auth responses
#[test]
fn auth_responses_carry_current_role_and_keep_other_fields() {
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
