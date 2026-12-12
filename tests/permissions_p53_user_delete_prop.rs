//! Feature: laranas-feature-proposals, Property 53: deleting a user through the
//! ORM always clears that user's `model_has_roles` / `model_has_permissions`
//! rows and leaves every other user's pivots unchanged (library backend).
//!
//! **Validates: Requirements 21.14**
//!
//! Runs on a temporary SQLite database migrated by the application. Users are
//! created through the model, roles through `assign_role`, direct permissions
//! through the library `Registrar`.

use app::models::User;
use app::services::permissions::{self, GUARD, MODEL_TYPE};
use laravel::db;
use laravel::model::create;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use spatie_permission::Subject;

const CASES: u32 = 20;
const USERS: usize = 4;
const NAMES: usize = 4;

#[derive(Debug, Clone)]
struct Case {
    roles: Vec<Vec<bool>>,
    perms: Vec<Vec<bool>>,
    victim: usize,
}

fn case() -> impl Strategy<Value = Case> {
    let grid = || prop::collection::vec(prop::collection::vec(any::<bool>(), NAMES), USERS);
    (grid(), grid(), 0..USERS).prop_map(|(roles, perms, victim)| Case { roles, perms, victim })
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-p53");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "permissions-p53-test-secret-0123456789"),
        ])
        .create()
}

/// `(role pivot count, role id sum, permission pivot count, permission id sum)`.
async fn fingerprint(user_id: u64) -> Result<(i64, i64, i64, i64), String> {
    let model_type = MODEL_TYPE;
    let e = |e: laravel::Error| format!("{e:?}");
    let roles =
        db::query!("SELECT COUNT(*) FROM model_has_roles WHERE model_id = {user_id} AND model_type = {model_type}")
            .scalar::<i64>()
            .await
            .map_err(e)?
            .unwrap_or(0);
    let role_sum = db::query!(
        "SELECT COALESCE(SUM(role_id), 0) FROM model_has_roles WHERE model_id = {user_id} AND model_type = {model_type}"
    )
    .scalar::<i64>()
    .await
    .map_err(e)?
    .unwrap_or(0);
    let perms = db::query!(
        "SELECT COUNT(*) FROM model_has_permissions WHERE model_id = {user_id} AND model_type = {model_type}"
    )
    .scalar::<i64>()
    .await
    .map_err(e)?
    .unwrap_or(0);
    let perm_sum = db::query!(
        "SELECT COALESCE(SUM(permission_id), 0) FROM model_has_permissions \
         WHERE model_id = {user_id} AND model_type = {model_type}"
    )
    .scalar::<i64>()
    .await
    .map_err(e)?
    .unwrap_or(0);
    Ok((roles, role_sum, perms, perm_sum))
}

async fn check_case(n: usize, case: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let tag = uuid::Uuid::new_v4();
    let registrar = permissions::library::registrar().await.map_err(e)?;

    let mut ids = Vec::new();
    for u in 0..USERS {
        let username = format!("p53-{n}-{u}-{tag}");
        let user = create!(User {
            name: "Nguoi Dung",
            username: username.as_str(),
            password: "password",
        })
        .await
        .map_err(e)?;
        ids.push(user.id);
        for (r, on) in case.roles[u].iter().enumerate() {
            if *on {
                permissions::assign_role(user.id, &format!("p53.{tag}.role.{r}"))
                    .await
                    .map_err(e)?;
            }
        }
        for (p, on) in case.perms[u].iter().enumerate() {
            if *on {
                let id = permissions::ensure_permission(&format!("p53.{tag}.perm.{p}"))
                    .await
                    .map_err(e)?;
                registrar
                    .user(Subject::new(MODEL_TYPE, user.id, GUARD))
                    .map_err(e)?
                    .give_permission_to(id as i64)
                    .await
                    .map_err(e)?;
            }
        }
    }

    let mut before = Vec::new();
    for id in &ids {
        before.push(fingerprint(*id).await?);
    }
    let expected_roles = case.roles[case.victim].iter().filter(|b| **b).count();
    let expected_perms = case.perms[case.victim].iter().filter(|b| **b).count();
    if before[case.victim].0 != expected_roles as i64 || before[case.victim].2 != expected_perms as i64 {
        return Err(format!("setup produced unexpected pivots {:?}", before[case.victim]));
    }

    let victim = User::find(ids[case.victim]).await.map_err(e)?.expect("victim exists");
    victim.delete().await.map_err(e)?;

    for (u, id) in ids.iter().enumerate() {
        let after = fingerprint(*id).await?;
        if u == case.victim {
            if after != (0, 0, 0, 0) {
                return Err(format!("deleted user {id} still has pivots {after:?}"));
            }
        } else if after != before[u] {
            return Err(format!("user {id} pivots changed: {:?} -> {after:?}", before[u]));
        }
    }
    Ok(())
}

// Feature: laranas-feature-proposals, Property 53: deleting a user clears only that user's permission pivots
#[test]
fn deleting_a_user_clears_only_that_users_pivots() {
    let cases = cases();
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            for (n, case) in cases.iter().enumerate() {
                if let Err(message) = check_case(n, case).await {
                    panic!("case {n} failed: {message}\ncase: {case:#?}");
                }
            }
        }));
}
