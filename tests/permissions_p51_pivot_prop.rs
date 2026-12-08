//! Feature: laranas-feature-proposals, Property 51: the `model_has_roles` /
//! `model_has_permissions` pivots always record the right `model_type`, the
//! linked role/permission has `guard_name = 'api'`, `model_has_roles.created_at`
//! is set, and no pivot row is duplicated (library backend).
//!
//! **Validates: Requirements 21.6, 21.7**
//!
//! Runs on a temporary SQLite database migrated by the application. Each case
//! applies a random sequence of `assign_role` calls and direct permission
//! grants (through the library `Registrar`, the wrapper has no direct-grant
//! function) to random users, then inspects the raw pivot rows.

use std::collections::BTreeSet;

use app::models::User;
use app::services::permissions::{self, GUARD, MODEL_TYPE};
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use spatie_permission::Subject;

const CASES: u32 = 30;
const USERS: usize = 3;
const NAMES: usize = 4;

#[derive(Debug, Clone)]
enum Op {
    AssignRole { user: usize, role: usize },
    GrantPermission { user: usize, permission: usize },
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0..USERS, 0..NAMES).prop_map(|(user, role)| Op::AssignRole { user, role }),
        (0..USERS, 0..NAMES).prop_map(|(user, permission)| Op::GrantPermission { user, permission }),
    ]
}

fn cases() -> Vec<Vec<Op>> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = prop::collection::vec(op(), 1..16);
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-p51");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "permissions-p51-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Pivot', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id");
    Ok(User::find(id).await?.expect("user"))
}

async fn count_of(label: &str, query: laravel::Result<Option<i64>>) -> Result<i64, String> {
    query
        .map(|n| n.unwrap_or(0))
        .map_err(|e| format!("{label} query failed: {e:?}"))
}

async fn check_pivots(
    expected_roles: &BTreeSet<(u64, String)>,
    expected_perms: &BTreeSet<(u64, String)>,
) -> Result<(), String> {
    let model_type = MODEL_TYPE;
    let guard = GUARD;

    let total_roles = count_of(
        "roles total",
        db::query!("SELECT COUNT(*) FROM model_has_roles").scalar::<i64>().await,
    )
    .await?;
    let total_perms = count_of(
        "perms total",
        db::query!("SELECT COUNT(*) FROM model_has_permissions")
            .scalar::<i64>()
            .await,
    )
    .await?;
    if total_roles != i64::try_from(expected_roles.len()).unwrap() {
        return Err(format!(
            "model_has_roles has {total_roles} rows, expected {}",
            expected_roles.len()
        ));
    }
    if total_perms != i64::try_from(expected_perms.len()).unwrap() {
        return Err(format!(
            "model_has_permissions has {total_perms} rows, expected {}",
            expected_perms.len()
        ));
    }

    let checks = [
        (
            "model_has_roles with wrong model_type",
            db::query!("SELECT COUNT(*) FROM model_has_roles WHERE model_type <> {model_type}")
                .scalar::<i64>()
                .await,
        ),
        (
            "model_has_permissions with wrong model_type",
            db::query!("SELECT COUNT(*) FROM model_has_permissions WHERE model_type <> {model_type}")
                .scalar::<i64>()
                .await,
        ),
        (
            "model_has_roles joined to a non-api role",
            db::query!(
                "SELECT COUNT(*) FROM model_has_roles m JOIN roles r ON r.id = m.role_id WHERE r.guard_name <> {guard}"
            )
            .scalar::<i64>()
            .await,
        ),
        (
            "model_has_permissions joined to a non-api permission",
            db::query!(
                "SELECT COUNT(*) FROM model_has_permissions m JOIN permissions p ON p.id = m.permission_id \
                 WHERE p.guard_name <> {guard}"
            )
            .scalar::<i64>()
            .await,
        ),
        (
            "model_has_roles with NULL created_at",
            db::query!("SELECT COUNT(*) FROM model_has_roles WHERE created_at IS NULL")
                .scalar::<i64>()
                .await,
        ),
        (
            "duplicate model_has_roles rows",
            db::query!(
                "SELECT COUNT(*) FROM (SELECT 1 FROM model_has_roles GROUP BY role_id, model_id, model_type \
                 HAVING COUNT(*) > 1) d"
            )
            .scalar::<i64>()
            .await,
        ),
        (
            "duplicate model_has_permissions rows",
            db::query!(
                "SELECT COUNT(*) FROM (SELECT 1 FROM model_has_permissions GROUP BY permission_id, model_id, \
                 model_type HAVING COUNT(*) > 1) d"
            )
            .scalar::<i64>()
            .await,
        ),
    ];
    for (label, result) in checks {
        let n = count_of(label, result).await?;
        if n != 0 {
            return Err(format!("{n} {label}"));
        }
    }

    // Every expected (user, name) pair is actually present with the right guard.
    for (user_id, name) in expected_roles {
        let n = count_of(
            "role pair",
            db::query!(
                "SELECT COUNT(*) FROM model_has_roles m JOIN roles r ON r.id = m.role_id \
                 WHERE m.model_id = {user_id} AND m.model_type = {model_type} AND r.name = {name} \
                 AND r.guard_name = {guard}"
            )
            .scalar::<i64>()
            .await,
        )
        .await?;
        if n != 1 {
            return Err(format!("role `{name}` for user {user_id} has {n} pivot rows"));
        }
    }
    for (user_id, name) in expected_perms {
        let n = count_of(
            "permission pair",
            db::query!(
                "SELECT COUNT(*) FROM model_has_permissions m JOIN permissions p ON p.id = m.permission_id \
                 WHERE m.model_id = {user_id} AND m.model_type = {model_type} AND p.name = {name} \
                 AND p.guard_name = {guard}"
            )
            .scalar::<i64>()
            .await,
        )
        .await?;
        if n != 1 {
            return Err(format!("permission `{name}` for user {user_id} has {n} pivot rows"));
        }
    }
    Ok(())
}

async fn check_case(n: usize, ops: &[Op]) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let tag = uuid::Uuid::new_v4();
    let mut users = Vec::new();
    for _ in 0..USERS {
        users.push(insert_user().await.map_err(e)?.id);
    }
    let registrar = permissions::library::registrar().await.map_err(e)?;

    let mut expected_roles = BTreeSet::new();
    let mut expected_perms = BTreeSet::new();
    for op in ops {
        match op {
            Op::AssignRole { user, role } => {
                let name = format!("p51.{n}.{tag}.role.{role}");
                permissions::assign_role(users[*user], &name).await.map_err(e)?;
                expected_roles.insert((users[*user], name));
            }
            Op::GrantPermission { user, permission } => {
                let name = format!("p51.{n}.{tag}.perm.{permission}");
                let id = permissions::ensure_permission(&name).await.map_err(e)?;
                registrar
                    .user(Subject::new(MODEL_TYPE, users[*user], GUARD))
                    .map_err(e)?
                    .give_permission_to(id as i64)
                    .await
                    .map_err(e)?;
                expected_perms.insert((users[*user], name));
            }
        }
    }
    check_pivots(&expected_roles, &expected_perms).await?;

    // Clean the pivots so the next case starts from an empty table.
    for (user_id, name) in &expected_roles {
        permissions::remove_role(*user_id, name).await.map_err(e)?;
    }
    for (user_id, name) in &expected_perms {
        let id = permissions::ensure_permission(name).await.map_err(e)?;
        registrar
            .user(Subject::new(MODEL_TYPE, *user_id, GUARD))
            .map_err(e)?
            .revoke_permission_to(id as i64)
            .await
            .map_err(e)?;
    }
    Ok(())
}

// Feature: laranas-feature-proposals, Property 51: pivots always record the right model_type, guard_name and created_at
#[test]
fn pivots_record_model_type_guard_and_created_at_without_duplicates() {
    let cases = cases();
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            for (n, ops) in cases.iter().enumerate() {
                if let Err(message) = check_case(n, ops).await {
                    panic!("case {n} failed: {message}\nops: {ops:#?}");
                }
            }
        }));
}
