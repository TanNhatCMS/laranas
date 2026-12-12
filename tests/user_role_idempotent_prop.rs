//! Feature: laranas-feature-proposals, Property 42: changing a role is
//! idempotent and never leaves more than one of the two global roles.
//!
//! **Validates: Requirements 17.4, 17.8**
//!
//! Runs the real handler `POST /api/v1/admin/users/set-role` against an
//! in-process SQLite database migrated with the application's migrations. Users
//! and roles are created through `permissions`. Each case applies a sequence of
//! `set-role` commands to a target user (who also holds a folder role that must
//! survive). After every command the target must hold exactly the requested
//! global role and no other of `admin`/`manager`; resending the same role must
//! return the same result and add no `model_has_roles` row.

use app::models::User;
use app::services::permissions;
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use serde_json::json;

const CASES: u32 = 100;
const FOLDER_ROLE: &str = "Folder.1.viewer";
const ROLES: [&str; 3] = ["member", "manager", "admin"];

#[derive(Debug, Clone)]
struct Case {
    /// Initial global roles of the target: `admin` and/or `manager` flags.
    start_admin: bool,
    start_manager: bool,
    /// Indices into `ROLES`.
    commands: Vec<usize>,
}

fn case() -> impl Strategy<Value = Case> {
    (any::<bool>(), any::<bool>(), prop::collection::vec(0usize..3, 1..8)).prop_map(
        |(start_admin, start_manager, commands)| Case {
            start_admin,
            start_manager,
            commands,
        },
    )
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/user-role-idempotent");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "user-role-idempotent-test-secret-0123456789"),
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

async fn role_rows(user_id: u64) -> Result<i64, String> {
    db::query!("SELECT COUNT(*) FROM model_has_roles WHERE model_id = {user_id}")
        .scalar::<i64>()
        .await
        .map(|n| n.unwrap_or(0))
        .map_err(|e| format!("{e:?}"))
}

async fn set_role(app: &Application, admin: &User, user_id: u64, role: &str) -> (u16, serde_json::Value) {
    let res = app
        .post("/api/v1/admin/users/set-role")
        .acting_as(admin)
        .json(json!({ "user_id": user_id, "role": role }))
        .await;
    (res.status().as_u16(), res.json())
}

async fn check_global_roles(user_id: u64, role: &str) -> Result<(), String> {
    let names = permissions::role_names(user_id).await.map_err(|e| format!("{e:?}"))?;
    let has_admin = names.iter().any(|n| n == "admin");
    let has_manager = names.iter().any(|n| n == "manager");
    let (want_admin, want_manager) = (role == "admin", role == "manager");
    if has_admin != want_admin || has_manager != want_manager {
        return Err(format!("after `{role}` roles are {names:?}"));
    }
    if !names.iter().any(|n| n == FOLDER_ROLE) {
        return Err(format!("folder role lost after `{role}`: {names:?}"));
    }
    Ok(())
}

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    // The acting admin stays admin, so the last-admin guard never blocks.
    let actor = insert_user().await.map_err(e)?;
    permissions::assign_role(actor.id, "admin").await.map_err(e)?;
    let target = insert_user().await.map_err(e)?;
    permissions::assign_role(target.id, FOLDER_ROLE).await.map_err(e)?;
    if c.start_admin {
        permissions::assign_role(target.id, "admin").await.map_err(e)?;
    }
    if c.start_manager {
        permissions::assign_role(target.id, "manager").await.map_err(e)?;
    }

    for &index in &c.commands {
        let role = ROLES[index];
        let (status, body) = set_role(app, &actor, target.id, role).await;
        if status != 200 {
            return Err(format!("`{role}` returned {status}: {body}"));
        }
        check_global_roles(target.id, role).await?;
        let rows = role_rows(target.id).await?;

        let (status2, body2) = set_role(app, &actor, target.id, role).await;
        if status2 != status || body2["role"] != body["role"] || body2["success"] != body["success"] {
            return Err(format!("resending `{role}` differed: {body} vs {body2}"));
        }
        check_global_roles(target.id, role).await?;
        let rows2 = role_rows(target.id).await?;
        if rows2 != rows {
            return Err(format!("resending `{role}` changed rows {rows} -> {rows2}"));
        }
    }
    Ok(())
}

// Feature: laranas-feature-proposals, Property 42: set-role is idempotent and keeps at most one global role
#[test]
fn set_role_is_idempotent_and_leaves_one_global_role() {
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
