//! Property 49: `ensure_role` / `ensure_permission` is a concurrency-safe
//! find-or-create (Task 3.11, Req 21.8, 21.21).
//!
//! Runs on PostgreSQL through `app::configure()` without `refresh_database`
//! (library backend), so the unique-key race is real. Without a reachable
//! PostgreSQL test database the test prints `SKIPPED` and passes.

use app::services::permissions;
use laravel::config::database::{ConnectionConfig, Database};
use laravel::db::sqlx::AssertSqlSafe;
use laravel::db::{self, DatabaseManager, col};
use proptest::prelude::*;
use proptest::test_runner::{Config, TestCaseError, TestRunner};
use spatie_permission::{Identifier, Permission, Registrar, Role};

const GUARD: &str = permissions::GUARD;

fn database_url() -> Option<String> {
    let url = std::env::var("PERMISSIONS_RACE_POSTGRES_URL").ok().or_else(|| {
        let file =
            std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".env.testing")).ok()?;
        file.lines()
            .find_map(|line| line.trim().strip_prefix("DATABASE_URL=").map(|v| v.trim().to_string()))
    })?;
    let name = url.rsplit('/').next()?.split('?').next()?.to_ascii_lowercase();
    (url.starts_with("postgres") && name.contains("test")).then_some(url)
}

async fn reachable(url: &str) -> bool {
    let manager = DatabaseManager::new(&Database::default(), env!("CARGO_MANIFEST_DIR"));
    let (path, query) = url.split_once('?').map_or((url, None), |(p, q)| (p, Some(q)));
    let suffix = query.map(|q| format!("?{q}")).unwrap_or_default();
    let (server, name) = path.rsplit_once('/').unwrap_or((path, ""));
    if let Ok(admin) = manager.connect(ConnectionConfig::new(format!("{server}/postgres{suffix}"))) {
        // Fails harmlessly when the database already exists.
        let _ = admin
            .query(AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
            .statement()
            .await;
    }
    let Ok(connection) = manager.connect(ConnectionConfig::new(url.to_string())) else {
        return false;
    };
    connection.query("SELECT 1").select().await.is_ok()
}

fn application(url: &str) -> laravel::Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("PERMISSION_CACHE_KEY", "laranas.permission.names"),
            ("PERMISSION_CACHE_SECONDS", "86400"),
            ("PERMISSION_EVENTS", "false"),
            ("PERMISSION_GUARD", "api"),
            ("PERMISSION_TEAMS", "false"),
            ("PERMISSION_WILDCARD", "false"),
            ("QUEUE_CONNECTION", "sync"),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url),
            ("JWT_SECRET", "permissions-p49-test-secret-0123456789"),
            ("APP_URL", "http://localhost"),
            ("URL_SIGNER_KEY", "test-url-signer-key-0123456789abcdefghij"),
        ])
        .create()
}

async fn rows(table: &str, name: &str) -> laravel::Result<u64> {
    db::table(table)
        .filter(col("name").eq(name) & col("guard_name").eq(GUARD))
        .count()
        .await
}

async fn cleanup(role: &str, permission: &str) -> laravel::Result<()> {
    let registrar = laravel::resolve::<Registrar<Role>>().await?;
    if let Ok(found) = registrar.find_role(Identifier::Name(role.into()), GUARD, None).await {
        registrar.delete_role(&found).await?;
    }
    let found: Result<Permission, _> = registrar
        .find_permission(Identifier::Name(permission.into()), GUARD)
        .await;
    if let Ok(found) = found {
        registrar.delete_permission(&found).await?;
    }
    Ok(())
}

/// Races `tasks` callers per name; returns the ids seen and the row counts.
async fn race(
    app: &laravel::Application,
    tasks: usize,
    role: &str,
    permission: &str,
) -> (Vec<laravel::Result<(u64, u64)>>, (u64, u64)) {
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..tasks {
        let app = app.clone();
        let (role, permission) = (role.to_string(), permission.to_string());
        set.spawn(async move {
            app.scope(async || {
                let role_id = permissions::ensure_role(&role).await?;
                let permission_id = permissions::ensure_permission(&permission).await?;
                Ok((role_id, permission_id))
            })
            .await
        });
    }
    let mut results = Vec::new();
    while let Some(joined) = set.join_next().await {
        results.push(joined.expect("task panicked"));
    }
    let counts = (
        rows("roles", role).await.unwrap_or(u64::MAX),
        rows("permissions", permission).await.unwrap_or(u64::MAX),
    );
    (results, counts)
}

// Feature: laranas-feature-proposals, Property 49: ensure_* is a concurrency-safe find-or-create
/// **Validates: Requirements 21.8, 21.21**
#[test]
fn ensure_role_and_permission_are_concurrency_safe_find_or_create() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    let Some(url) = database_url() else {
        eprintln!("SKIPPED Postgres: no PostgreSQL test database URL (name must contain `test`)");
        return;
    };
    if !runtime.block_on(reachable(&url)) {
        eprintln!("SKIPPED Postgres: server is not reachable");
        return;
    }
    let app = application(&url);

    let mut runner = TestRunner::new(Config {
        cases: 20,
        ..Config::default()
    });
    let outcome = runner.run(&(2usize..=16, any::<u128>()), |(tasks, seed)| {
        let suffix = uuid::Uuid::from_u128(seed);
        let role = format!("p49.role.{suffix}");
        let permission = format!("p49.permission.{suffix}");
        let handle = app.clone();
        let (results, counts, cleaned, after) = runtime.block_on(app.scope(async || {
            let (results, counts) = race(&handle, tasks, &role, &permission).await;
            // Clean up before asserting so a failure leaves no rows behind.
            let cleaned = cleanup(&role, &permission).await;
            let after = (rows("roles", &role).await, rows("permissions", &permission).await);
            (results, counts, cleaned, after)
        }));

        let errors: Vec<String> = results
            .iter()
            .filter_map(|r| r.as_ref().err().map(|e| format!("{e:?}")))
            .collect();
        prop_assert!(errors.is_empty(), "ensure_* calls failed: {errors:?}");
        prop_assert_eq!(counts, (1, 1), "exactly one role row and one permission row");
        let ids: Vec<(u64, u64)> = results.into_iter().map(Result::unwrap).collect();
        prop_assert!(ids.iter().all(|id| *id == ids[0]), "every call returns the same ids");
        cleaned.map_err(|e| TestCaseError::fail(format!("cleanup: {e:?}")))?;
        prop_assert_eq!((after.0.ok(), after.1.ok()), (Some(0), Some(0)), "rows were cleaned up");
        Ok(())
    });
    if let Err(error) = outcome {
        panic!("{error}");
    }
}
