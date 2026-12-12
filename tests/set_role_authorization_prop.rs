//! Feature: laranas-feature-proposals, Property 43: `set-role` only lets Admin
//! through and never changes the target's roles when the request is refused.
//!
//! **Validates: Requirements 17.5**
//!
//! Runs the real `POST /api/v1/admin/users/set-role` route against an
//! in-process SQLite database migrated with the application's migrations.
//! Callers without the global `admin` role (member, manager, folder role only)
//! must get HTTP 403, guests must get 401, and in both cases the target's role
//! names stay identical, whichever role is requested and whoever the target is
//! (including the caller itself).

use app::models::User;
use app::services::permissions;
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;
const URI: &str = "/api/v1/admin/users/set-role";

#[derive(Debug, Clone, Copy, PartialEq)]
enum Caller {
    Guest,
    Member,
    FolderRoleOnly,
    Manager,
}

#[derive(Debug, Clone)]
struct Case {
    caller: Caller,
    target_roles: Vec<&'static str>,
    requested: &'static str,
    target_is_caller: bool,
}

fn case() -> impl Strategy<Value = Case> {
    (
        prop_oneof![
            Just(Caller::Guest),
            Just(Caller::Member),
            Just(Caller::FolderRoleOnly),
            Just(Caller::Manager),
        ],
        prop_oneof![
            Just(vec![]),
            Just(vec!["manager"]),
            Just(vec!["admin"]),
            Just(vec!["Folder.1.editor"]),
            Just(vec!["manager", "Folder.1.admin"]),
        ],
        prop_oneof![Just("member"), Just("manager"), Just("admin")],
        any::<bool>(),
    )
        .prop_map(|(caller, target_roles, requested, target_is_caller)| Case {
            caller,
            target_roles,
            requested,
            target_is_caller,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/set-role-authorization");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "set-role-authorization-test-secret-0123456789"),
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
    let mut roles = permissions::role_names(user_id).await.map_err(|e| format!("{e:?}"))?;
    roles.sort();
    Ok(roles)
}

async fn check(app: &Application, case: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let caller = insert_user().await.map_err(e)?;
    let caller_roles: &[&str] = match case.caller {
        Caller::Guest | Caller::Member => &[],
        Caller::FolderRoleOnly => &["Folder.1.admin"],
        Caller::Manager => &["manager"],
    };
    for role in caller_roles {
        permissions::assign_role(caller.id, role).await.map_err(e)?;
    }
    let target = if case.target_is_caller {
        caller.clone()
    } else {
        let target = insert_user().await.map_err(e)?;
        for role in &case.target_roles {
            permissions::assign_role(target.id, role).await.map_err(e)?;
        }
        target
    };

    let before = sorted_roles(target.id).await?;
    let body = serde_json::json!({ "user_id": target.id, "role": case.requested });
    let response = if case.caller == Caller::Guest {
        app.post(URI).json(body).await
    } else {
        app.post(URI).acting_as(&caller).json(body).await
    };
    let status = response.status().as_u16();
    let expected = if case.caller == Caller::Guest { 401 } else { 403 };
    if status != expected {
        return Err(format!("{case:?} got {status}, expected {expected}"));
    }
    let after = sorted_roles(target.id).await?;
    if before != after {
        return Err(format!("{case:?} changed roles {before:?} -> {after:?}"));
    }
    Ok(())
}

// Feature: laranas-feature-proposals, Property 43: set-role admin only
#[test]
fn set_role_refused_for_non_admin_and_leaves_roles_unchanged() {
    let cases = cases();
    let app = application();
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            for (n, case) in cases.iter().enumerate() {
                if let Err(message) = check(&handle, case).await {
                    panic!("case {n} failed: {message}");
                }
            }
        }));
}
