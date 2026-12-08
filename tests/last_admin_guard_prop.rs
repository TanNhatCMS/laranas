//! Property test: the last-admin guard blocks exactly when it should (Req 17.6).
//!
//! Runs the real `POST /api/v1/admin/users/set-role` handler on PostgreSQL
//! (the handler serialises role changes with `pg_advisory_xact_lock`, so SQLite
//! cannot exercise the guard). Each case builds a random set of users with
//! random global roles, picks a target and a new role, and checks:
//! - demoting the target (to `member` or `manager`) is rejected with 400 and
//!   leaves the role unchanged iff the target is the only admin;
//! - every other request returns 200 and the target ends with the new role.
//!
//! A second part races two requests that demote each other in an
//! exactly-two-admin set: at most one may be accepted and one admin must
//! remain.
//!
//! The test runs in its own database `<name>_lastadmin` (created on demand next
//! to the test database, refreshed on boot), so it does not disturb other tests.
//! The base URL comes from `LAST_ADMIN_TEST_POSTGRES_URL`,
//! `MIGRATION_TEST_POSTGRES_URL` or `DATABASE_URL` in `.env.testing`; its
//! database name must contain `test`. Without a reachable PostgreSQL the test
//! prints `SKIPPED` and passes.

use app::models::User;
use app::services::permissions;
use app::services::role_policy::{GlobalRole, RolePolicy};
use laravel::config::database::{ConnectionConfig, Database};
use laravel::db::sqlx::AssertSqlSafe;
use laravel::db::{self, DatabaseManager};
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 40;
const RACES: usize = 10;

#[derive(Debug, Clone)]
struct Case {
    roles: Vec<GlobalRole>,
    target: usize,
    new_role: GlobalRole,
}

fn role() -> impl Strategy<Value = GlobalRole> {
    prop_oneof![
        Just(GlobalRole::Member),
        Just(GlobalRole::Manager),
        Just(GlobalRole::Admin)
    ]
}

fn case() -> impl Strategy<Value = Case> {
    // Few admins in most cases so the single-admin boundary is hit often.
    let roles = prop::collection::vec(
        prop_oneof![3 => Just(GlobalRole::Admin), 1 => Just(GlobalRole::Member), 1 => Just(GlobalRole::Manager)],
        1..6,
    );
    (roles, any::<prop::sample::Index>(), role()).prop_map(|(mut roles, target, new_role)| {
        if !roles.contains(&GlobalRole::Admin) {
            roles[0] = GlobalRole::Admin;
        }
        let target = target.index(roles.len());
        Case {
            roles,
            target,
            new_role,
        }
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

fn base_url() -> Option<String> {
    let from_env = ["LAST_ADMIN_TEST_POSTGRES_URL", "MIGRATION_TEST_POSTGRES_URL"]
        .iter()
        .find_map(|key| std::env::var(key).ok());
    let url = from_env.or_else(|| {
        let file =
            std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".env.testing")).ok()?;
        file.lines()
            .find_map(|line| line.trim().strip_prefix("DATABASE_URL=").map(|v| v.trim().to_string()))
    })?;
    if !url.starts_with("postgres") {
        return None;
    }
    let name = url.rsplit('/').next()?.split('?').next()?.to_ascii_lowercase();
    name.contains("test").then_some(url)
}

/// `(base connection url, dedicated database url)`.
fn urls(base: &str) -> (String, String) {
    let (path, query) = base.split_once('?').map_or((base, None), |(p, q)| (p, Some(q)));
    let suffix = query.map(|q| format!("?{q}")).unwrap_or_default();
    let (server, name) = path.rsplit_once('/').unwrap_or((path, ""));
    // The base database may not exist yet, so connect to `postgres` to create ours.
    (
        format!("{server}/postgres{suffix}"),
        format!("{server}/{name}_lastadmin{suffix}"),
    )
}

/// Prepares the dedicated database; `None` (after printing why) skips the test.
async fn prepare_database() -> Option<String> {
    let Some(base) = base_url() else {
        eprintln!("SKIPPED Postgres: no PostgreSQL test database URL (name must contain `test`)");
        return None;
    };
    let (base_url, own_url) = urls(&base);
    let manager = DatabaseManager::new(&Database::default(), env!("CARGO_MANIFEST_DIR"));
    let Ok(admin) = manager.connect(ConnectionConfig::new(base_url)) else {
        eprintln!("SKIPPED Postgres: cannot create connection");
        return None;
    };
    if let Err(error) = admin.query("SELECT 1").select().await {
        eprintln!("SKIPPED Postgres: server is not reachable: {error:?}");
        return None;
    }
    let name = own_url.rsplit('/').next()?.split('?').next()?.to_string();
    // Fails harmlessly when the database already exists.
    let _ = admin
        .query(AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
        .statement()
        .await;
    let Ok(own) = manager.connect(ConnectionConfig::new(own_url.clone())) else {
        eprintln!("SKIPPED Postgres: cannot connect to `{name}`");
        return None;
    };
    if own.query("SELECT 1").select().await.is_err() {
        eprintln!("SKIPPED Postgres: cannot use database `{name}`");
        return None;
    }
    Some(own_url)
}

fn application(url: &str) -> laravel::Application {
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url),
            ("JWT_SECRET", "last-admin-guard-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Guard', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id");
    Ok(User::find(id).await?.expect("user"))
}

async fn give_role(user_id: u64, role: GlobalRole) -> laravel::Result<()> {
    match role {
        GlobalRole::Member => {}
        GlobalRole::Manager => {
            permissions::ensure_role("manager").await?;
            permissions::assign_role(user_id, "manager").await?;
        }
        GlobalRole::Admin => {
            permissions::ensure_role("admin").await?;
            permissions::assign_role(user_id, "admin").await?;
        }
    }
    Ok(())
}

async fn clear_roles(users: &[User]) -> laravel::Result<()> {
    for user in users {
        permissions::remove_role(user.id, "admin").await?;
        permissions::remove_role(user.id, "manager").await?;
    }
    Ok(())
}

async fn set_role(app: &Application, actor: &User, user_id: u64, role: GlobalRole) -> u16 {
    app.post("/api/v1/admin/users/set-role")
        .acting_as(actor)
        .json(serde_json::json!({ "user_id": user_id, "role": role.as_str() }))
        .await
        .status()
        .as_u16()
}

async fn admin_count() -> Result<i64, String> {
    permissions::count_users_with_role("admin")
        .await
        .map(|n| n as i64)
        .map_err(|e| format!("{e:?}"))
}

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let mut users = Vec::new();
    for role in &c.roles {
        let user = insert_user().await.map_err(e)?;
        give_role(user.id, *role).await.map_err(e)?;
        users.push(user);
    }
    let result = async {
        let actor = &users[c.roles.iter().position(|r| *r == GlobalRole::Admin).expect("an admin")];
        let target = &users[c.target];
        let old = c.roles[c.target];
        let admins = c.roles.iter().filter(|r| **r == GlobalRole::Admin).count();
        let blocked = old == GlobalRole::Admin && c.new_role != GlobalRole::Admin && admins == 1;

        let status = set_role(app, actor, target.id, c.new_role).await;
        let now = RolePolicy::role_of(target.id).await.map_err(e)?;
        if blocked {
            if status != 400 || now != old {
                return Err(format!("expected 400 and unchanged role, got {status} and {now:?}"));
            }
        } else if status != 200 || now != c.new_role {
            return Err(format!("expected 200 and {:?}, got {status} and {now:?}", c.new_role));
        }
        Ok(())
    }
    .await;
    clear_roles(&users).await.map_err(e)?;
    result
}

async fn check_race(app: &Application) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let a = insert_user().await.map_err(e)?;
    let b = insert_user().await.map_err(e)?;
    give_role(a.id, GlobalRole::Admin).await.map_err(e)?;
    give_role(b.id, GlobalRole::Admin).await.map_err(e)?;
    let (first, second) = tokio::join!(
        set_role(app, &a, b.id, GlobalRole::Member),
        set_role(app, &b, a.id, GlobalRole::Manager)
    );
    let admins = admin_count().await;
    let accepted = [first, second].iter().filter(|s| **s == 200).count();
    let result = match admins {
        Ok(n) if accepted <= 1 && n == 2 - accepted as i64 && n >= 1 => Ok(()),
        other => Err(format!("statuses ({first}, {second}), admins left {other:?}")),
    };
    clear_roles(&[a, b]).await.map_err(e)?;
    result
}

// Feature: laranas-feature-proposals, Property 44: Last-admin guard chặn đúng lúc, không bao giờ sai cả hai chiều
/// **Validates: Requirements 17.6**
#[test]
fn last_admin_guard_blocks_exactly_when_it_should() {
    let cases = cases();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let Some(url) = runtime.block_on(prepare_database()) else {
        return;
    };
    let app = application(&url);
    let handle = app.clone();
    runtime.block_on(app.scope(async || {
        for (n, c) in cases.iter().enumerate() {
            if let Err(message) = check_case(&handle, c).await {
                panic!("case {n} failed: {message}\ncase: {c:#?}");
            }
        }
        for n in 0..RACES {
            if let Err(message) = check_race(&handle).await {
                panic!("race {n} failed: {message}");
            }
        }
    }));
}
