//! Concurrent "create drive" requests of one manager never pass the limit.
//!
//! Real commits are needed, so the test runs in its own database `<name>_managerdrives` next to the
//! test database. Without a reachable PostgreSQL it prints `SKIPPED` and passes.

use app::models::User;
use app::services::permissions;
use app::services::shared_drives::SharedDriveService;
use laravel::config::database::{ConnectionConfig, Database};
use laravel::db::AssertSqlSafe;
use laravel::db::{self, DatabaseManager};
use laravel::testing::prelude::*;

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
        format!("{server}/{name}_managerdrives{suffix}"),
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
            ("JWT_SECRET", "manager-drives-test-secret-0123456789"),
            ("MANAGER_MAX_DRIVES", "3"),
        ])
        .create()
}

async fn insert_manager() -> laravel::Result<User> {
    let username = format!("m-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Race', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id");
    permissions::ensure_role("manager").await?;
    permissions::assign_role(id, "manager").await?;
    Ok(User::find(id).await?.expect("user"))
}

async fn create(app: &Application, manager: &User) -> u16 {
    app.post("/api/v1/manager/drives/create")
        .acting_as(manager)
        .json(serde_json::json!({ "name": format!("d-{}", uuid::Uuid::new_v4()) }))
        .await
        .status()
        .as_u16()
}

#[test]
fn concurrent_requests_stop_at_the_limit() {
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
        app::models::Folder::home_id().await.expect("home");
        let manager = insert_manager().await.expect("manager");
        let (a, b, c, d, e) = tokio::join!(
            create(&handle, &manager),
            create(&handle, &manager),
            create(&handle, &manager),
            create(&handle, &manager),
            create(&handle, &manager),
        );
        let mut statuses = [a, b, c, d, e];
        statuses.sort_unstable();
        assert_eq!(statuses, [200, 200, 200, 403, 403]);
        assert_eq!(SharedDriveService::created_count(manager.id).await.expect("count"), 3);
    }));
}
