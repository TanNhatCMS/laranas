//! Property 62: a fresh install writes a non-null `created_at` when a role is
//! assigned (requirement 21.38, design A.2.17).
//!
//! All migrations run on an empty database, then random sequences of
//! `assign_role` / `remove_role` / assign again run on the library backend.
//! Every `model_has_roles` row must have a non-null `created_at`, checked with
//! a SELECT count and through `roles_with_created_at`. Each run uses its own
//! temporary database (SQLite file, or PostgreSQL `<test database>_p62` whose
//! public schema is reset first), never the shared `laranas_test`. Without a
//! reachable PostgreSQL the PostgreSQL part prints `SKIPPED` and passes.

use std::collections::{BTreeMap, BTreeSet};

use app::services::permissions;
use laravel::config::database::{ConnectionConfig, Database};
use laravel::db::sqlx::AssertSqlSafe;
use laravel::db::{self, DatabaseManager, col};
use laravel_database::db::migrations::Migrator;
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};

laravel::db::migrations!(fn migrations = "database/migrations");

const CASES: u32 = 12;
const USERS: u64 = 3;
const ROLES: usize = 3;

#[derive(Debug, Clone)]
enum Op {
    Assign(u64, usize),
    Remove(u64, usize),
}

fn ops() -> impl Strategy<Value = Vec<Op>> {
    let op = (any::<bool>(), 0..USERS, 0..ROLES).prop_map(|(assign, user, role)| {
        if assign {
            Op::Assign(user, role)
        } else {
            Op::Remove(user, role)
        }
    });
    prop::collection::vec(op, 1..=30)
}

fn manager() -> DatabaseManager {
    DatabaseManager::new(&Database::default(), env!("CARGO_MANIFEST_DIR"))
}

fn application(url: &str) -> laravel::Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("DATABASE_URL", url),
            ("DB_CONNECTION", "primary"),
            ("JWT_SECRET", "permissions-p62-test-secret-0123456789"),
            ("APP_URL", "http://localhost"),
            ("URL_SIGNER_KEY", "test-url-signer-key-0123456789abcdefghij"),
            ("PERMISSION_TEAMS", "false"),
        ])
        .create()
}

/// Applies a sequence and compares the pivot rows with a model.
async fn check_sequence(base: u64, sequence: &[Op]) -> Result<(), String> {
    let user_id = |user: u64| base * 8 + user;
    let role_name = |role: usize| format!("p62.role.{base}.{role}");
    let mut model: BTreeMap<u64, BTreeSet<String>> = BTreeMap::new();

    for op in sequence {
        match op {
            Op::Assign(user, role) => {
                permissions::assign_role(user_id(*user), &role_name(*role))
                    .await
                    .map_err(|e| format!("assign_role failed: {e:?}"))?;
                model.entry(*user).or_default().insert(role_name(*role));
            }
            Op::Remove(user, role) => {
                permissions::remove_role(user_id(*user), &role_name(*role))
                    .await
                    .map_err(|e| format!("remove_role failed: {e:?}"))?;
                model.entry(*user).or_default().remove(&role_name(*role));
            }
        }
        let nulls = db::table("model_has_roles")
            .filter(col("created_at").is_null())
            .count()
            .await
            .map_err(|e| format!("count failed: {e:?}"))?;
        if nulls != 0 {
            return Err(format!(
                "{nulls} model_has_roles rows have NULL created_at after {op:?}"
            ));
        }
    }

    for user in 0..USERS {
        let rows = permissions::roles_with_created_at(user_id(user))
            .await
            .map_err(|e| format!("roles_with_created_at failed: {e:?}"))?;
        if let Some((name, _)) = rows.iter().find(|(_, created_at)| created_at.is_none()) {
            return Err(format!("user {user}: role `{name}` has NULL created_at"));
        }
        let got: BTreeSet<String> = rows.into_iter().map(|(name, _)| name).collect();
        let want = model.get(&user).cloned().unwrap_or_default();
        if got != want {
            return Err(format!("user {user}: roles {got:?}, expected {want:?}"));
        }
    }
    Ok(())
}

/// Migrates the empty database behind `url`, then runs the property inside the
/// booted application scope (the migration reads `PermissionConfig`).
fn run(url: &str, label: &str) {
    let app = application(url);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(app.scope(async || {
        let connection = manager()
            .connect(ConnectionConfig::new(url.to_string()))
            .expect("connection");
        if label == "PostgreSQL" {
            for sql in ["DROP SCHEMA public CASCADE", "CREATE SCHEMA public"] {
                connection.query(sql).statement().await.expect("reset schema");
            }
        }
        let all = migrations();
        Migrator {
            connection,
            migrations: &all,
        }
        .migrate(|_| {})
        .await
        .expect("fresh install migrations");
    }));

    let mut runner = TestRunner::new(Config {
        cases: CASES,
        ..Config::default()
    });
    let outcome = runner.run(&(any::<u32>(), ops()), |(base, sequence)| {
        runtime
            .block_on(app.scope(async || check_sequence(u64::from(base), &sequence).await))
            .map_err(|message| proptest::test_runner::TestCaseError::fail(format!("{label}: {message}")))
    });
    if let Err(error) = outcome {
        panic!("{error}");
    }
}

// Feature: laranas-feature-proposals, Property 62: fresh install writes non-null created_at when a role is assigned
// Validates: Requirements 21.38
#[test]
fn sqlite_fresh_install_writes_created_at() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-p62");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!(
        "sqlite://{}?mode=rwc&journal_mode=memory&synchronous=off",
        path.to_string_lossy().replace('\\', "/")
    );
    run(&url, "SQLite");
}

fn base_url() -> Option<String> {
    let from_env = ["P62_TEST_POSTGRES_URL", "MIGRATION_TEST_POSTGRES_URL"]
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

/// `(maintenance database url, dedicated database url)`.
fn urls(base: &str) -> (String, String) {
    let (path, query) = base.split_once('?').map_or((base, None), |(p, q)| (p, Some(q)));
    let suffix = query.map(|q| format!("?{q}")).unwrap_or_default();
    let (server, name) = path.rsplit_once('/').unwrap_or((path, ""));
    (
        format!("{server}/postgres{suffix}"),
        format!("{server}/{name}_p62{suffix}"),
    )
}

async fn prepare_postgres() -> Option<String> {
    let Some(base) = base_url() else {
        eprintln!("SKIPPED Postgres: no PostgreSQL test database URL (name must contain `test`)");
        return None;
    };
    let (maintenance_url, own_url) = urls(&base);
    let manager = manager();
    let Ok(admin) = manager.connect(ConnectionConfig::new(maintenance_url)) else {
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

// Feature: laranas-feature-proposals, Property 62: fresh install writes non-null created_at when a role is assigned
// Validates: Requirements 21.38
#[test]
fn postgres_fresh_install_writes_created_at() {
    let probe = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let Some(url) = probe.block_on(prepare_postgres()) else {
        return;
    };
    drop(probe);
    run(&url, "PostgreSQL");
}
