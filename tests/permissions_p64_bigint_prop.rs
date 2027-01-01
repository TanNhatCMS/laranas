//! Property 64: on PostgreSQL the permission keys are always BIGINT and accept
//! every valid id (requirement 21.40).
//!
//! - `information_schema.columns.data_type` is `bigint` for every id / foreign
//!   key column of the five permission tables, on a fresh install and on the old
//!   hand-written schema after `migrate`.
//! - For random user ids in `[0, i64::MAX]` (boundaries included), `assign_role`
//!   followed by `has_role` gives the right answer and no other id is affected.
//!
//! Each test uses its own temporary database, never `laranas_test`:
//! `<test database>_p64` (fresh) and `<test database>_p64_old` (old schema),
//! created through the `postgres` maintenance database, public schema reset on
//! every run. The URL comes from `P64_TEST_POSTGRES_URL`,
//! `MIGRATION_TEST_POSTGRES_URL` or `DATABASE_URL` in `.env.testing`; its
//! database name must contain `test`. Without a reachable server the tests
//! print `SKIPPED` and pass. Rows are written only through `permissions::*`.

use std::collections::BTreeSet;

use app::services::permissions;
use laravel::config::database::{ConnectionConfig, Database};
use laravel::db::AssertSqlSafe;
use laravel::db::{Connection, DatabaseManager, Migrations, Transaction};
use laravel_database::db::migrations::MigrationsInternals;
use laravel_database::db::migrations::Migrator;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

laravel::db::migrations!(fn migrations = "database/migrations");

const PERMISSION_MIGRATION: &str = "2024_07_18_205049_create_permission_tables";
const CREATED_AT_MIGRATION: &str = "2026_12_06_000200_add_created_at_to_model_has_roles_table";
/// Later migrations that read or reference the permission tables: an old database runs them with the new code.
const NEEDS_PERMISSION_TABLES: [&str; 2] = [
    "2026_12_30_000200_convert_folder_roles_to_access_grants",
    "2026_12_30_000300_create_access_expirations_table",
];

const CASES: u32 = 20;
const I64_MAX: u64 = u64::MAX >> 1;

/// `(table, column)` pairs that hold ids and must be `bigint`.
const KEYS: &[(&str, &str)] = &[
    ("roles", "id"),
    ("permissions", "id"),
    ("model_has_permissions", "permission_id"),
    ("model_has_permissions", "model_id"),
    ("model_has_roles", "role_id"),
    ("model_has_roles", "model_id"),
    ("role_has_permissions", "permission_id"),
    ("role_has_permissions", "role_id"),
];

/// The old hand-written DDL of the five permission tables.
async fn legacy_permission_tables(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("permissions", |table| {
            table.big_increments("id");
            table.string("name");
            table.string("guard_name");
            table.timestamps();
            table.unique(["name", "guard_name"]);
        })
        .await?;
    tx.schema()
        .create("roles", |table| {
            table.big_increments("id");
            table.string("name");
            table.string("guard_name");
            table.timestamps();
            table.unique(["name", "guard_name"]);
        })
        .await?;
    tx.schema()
        .create("model_has_permissions", |table| {
            table.big_integer("permission_id");
            table.string("model_type");
            table.big_integer("model_id");
            table
                .index(["model_id", "model_type"])
                .name("model_has_permissions_model_id_model_type_index");
            table
                .foreign("permission_id")
                .references("permissions", ["id"])
                .cascade_on_delete();
            table
                .primary(["permission_id", "model_id", "model_type"])
                .name("model_has_permissions_permission_model_type_primary");
        })
        .await?;
    tx.schema()
        .create("model_has_roles", |table| {
            table.big_integer("role_id");
            table.string("model_type");
            table.big_integer("model_id");
            table
                .index(["model_id", "model_type"])
                .name("model_has_roles_model_id_model_type_index");
            table.foreign("role_id").references("roles", ["id"]).cascade_on_delete();
            table
                .primary(["role_id", "model_id", "model_type"])
                .name("model_has_roles_role_model_type_primary");
            table.timestamp("created_at").use_current();
        })
        .await?;
    tx.schema()
        .create("role_has_permissions", |table| {
            table.big_integer("permission_id");
            table.big_integer("role_id");
            table
                .foreign("permission_id")
                .references("permissions", ["id"])
                .cascade_on_delete();
            table.foreign("role_id").references("roles", ["id"]).cascade_on_delete();
            table
                .primary(["permission_id", "role_id"])
                .name("role_has_permissions_permission_id_role_id_primary");
        })
        .await
}

async fn rows(db: &Connection, sql: &str, columns: usize) -> Vec<Vec<String>> {
    let rows = db
        .query(AssertSqlSafe(sql.to_owned()))
        .use_write_connection()
        .select()
        .await
        .unwrap_or_else(|e| panic!("`{sql}` failed: {e:?}"));
    rows.iter()
        .map(|row| {
            (0..columns)
                .map(|i| row.try_get::<String>(i).expect("text column"))
                .collect()
        })
        .collect()
}

/// Every id / foreign key column of the five tables reports `bigint`.
async fn check_bigint(db: &Connection) -> Result<(), String> {
    let list = KEYS
        .iter()
        .map(|(t, _)| format!("'{t}'"))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>()
        .join(", ");
    let columns = rows(
        db,
        &format!(
            "SELECT CAST(table_name AS TEXT), CAST(column_name AS TEXT), CAST(data_type AS TEXT) \
             FROM information_schema.columns WHERE table_schema = 'public' AND table_name IN ({list})"
        ),
        3,
    )
    .await;
    for (table, column) in KEYS {
        let found = columns
            .iter()
            .find(|c| c[0] == *table && c[1] == *column)
            .ok_or_else(|| format!("{table}.{column} is missing"))?;
        if found[2] != "bigint" {
            return Err(format!("{table}.{column} is `{}`, expected `bigint`", found[2]));
        }
    }
    Ok(())
}

fn in_range_id() -> impl Strategy<Value = u64> {
    prop_oneof![Just(0), Just(1), Just(I64_MAX - 1), Just(I64_MAX), 0..=I64_MAX]
}

fn must<T>(result: laravel::Result<T>, what: String) -> Result<T, String> {
    result.map_err(|e| format!("{what}: {e:?}"))
}

/// `assign_role` then `has_role` for boundary and random ids, no overflow and
/// no leakage to neighbouring ids.
async fn check_ids() -> Result<(), String> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let mut ids: BTreeSet<u64> = BTreeSet::from([0, 1, I64_MAX - 1, I64_MAX]);
    let strategy = in_range_id();
    for _ in 0..CASES {
        ids.insert(strategy.new_tree(&mut runner).expect("generate").current());
    }

    for id in &ids {
        let role = format!("p64-{id}");
        must(permissions::assign_role(*id, &role).await, format!("assign_role({id})"))?;
        if !must(permissions::has_role(*id, &role).await, format!("has_role({id})"))? {
            return Err(format!("id {id}: has_role is false after assign_role"));
        }
        let names = must(permissions::role_names(*id).await, format!("role_names({id})"))?;
        if names != [role.clone()] {
            return Err(format!("id {id}: role_names = {names:?}"));
        }
    }
    for id in &ids {
        for other in [id.checked_sub(1), id.checked_add(1).filter(|v| *v <= I64_MAX)]
            .into_iter()
            .flatten()
            .filter(|v| !ids.contains(v))
        {
            let role = format!("p64-{id}");
            if must(permissions::has_role(other, &role).await, format!("has_role({other})"))? {
                return Err(format!("id {other} gained `{role}` from id {id}"));
            }
        }
    }
    Ok(())
}

fn manager() -> DatabaseManager {
    DatabaseManager::new(&Database::default(), env!("CARGO_MANIFEST_DIR"))
}

fn application(url: &str) -> laravel::Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("DATABASE_URL", url),
            ("DB_CONNECTION", "primary"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("JWT_SECRET", "permissions-p64-test-secret-0123456789"),
            ("APP_URL", "http://localhost"),
            ("URL_SIGNER_KEY", "test-url-signer-key-0123456789abcdefghij"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("PERMISSION_EVENTS", "false"),
            ("PERMISSION_GUARD", "api"),
            ("PERMISSION_TEAMS", "false"),
            ("PERMISSION_WILDCARD", "false"),
            ("QUEUE_CONNECTION", "sync"),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .create()
}

fn run(url: String, old_schema: bool) {
    let app = application(&url);
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let db = manager()
                .connect(ConnectionConfig::new(url.clone()))
                .expect("connection");
            for sql in ["DROP SCHEMA public CASCADE", "CREATE SCHEMA public"] {
                db.query(sql).statement().await.expect("reset schema");
            }
            let all = migrations();
            if old_schema {
                let old = all
                    .by_name()
                    .into_iter()
                    .filter(|(name, _)| {
                        *name != CREATED_AT_MIGRATION
                            && *name != PERMISSION_MIGRATION
                            && !NEEDS_PERMISSION_TABLES.contains(name)
                    })
                    .map(|(_, migration)| *migration)
                    .collect();
                Migrator {
                    connection: db.clone(),
                    migrations: &Migrations::__new(1, false, old),
                }
                .migrate(|_| {})
                .await
                .expect("old migrations");
                db.transaction(async |tx| legacy_permission_tables(tx).await)
                    .await
                    .expect("legacy tables");
                db.query(AssertSqlSafe(format!(
                    "INSERT INTO migrations (migration, batch) VALUES ('{PERMISSION_MIGRATION}', 1)"
                )))
                .statement()
                .await
                .expect("record permission migration");
                check_bigint(&db).await.unwrap_or_else(|m| panic!("old schema: {m}"));
            }
            Migrator {
                connection: db.clone(),
                migrations: &all,
            }
            .migrate(|_| {})
            .await
            .expect("migrate");
            let label = if old_schema {
                "old schema after migrate"
            } else {
                "fresh install"
            };
            check_bigint(&db).await.unwrap_or_else(|m| panic!("{label}: {m}"));
            check_ids().await.unwrap_or_else(|m| panic!("{label}: {m}"));
        }));
}

fn base_url() -> Option<String> {
    let from_env = ["P64_TEST_POSTGRES_URL", "MIGRATION_TEST_POSTGRES_URL"]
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
fn urls(base: &str, suffix_name: &str) -> (String, String) {
    let (path, query) = base.split_once('?').map_or((base, None), |(p, q)| (p, Some(q)));
    let suffix = query.map(|q| format!("?{q}")).unwrap_or_default();
    let (server, name) = path.rsplit_once('/').unwrap_or((path, ""));
    (
        format!("{server}/postgres{suffix}"),
        format!("{server}/{name}{suffix_name}{suffix}"),
    )
}

async fn prepare_postgres(suffix_name: &str) -> Option<String> {
    let Some(base) = base_url() else {
        eprintln!("SKIPPED Postgres: no PostgreSQL test database URL (name must contain `test`)");
        return None;
    };
    let (maintenance_url, own_url) = urls(&base, suffix_name);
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

fn run_on_postgres(suffix_name: &str, old_schema: bool) {
    let probe = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let Some(url) = probe.block_on(prepare_postgres(suffix_name)) else {
        return;
    };
    drop(probe);
    run(url, old_schema);
}

// Feature: laranas-feature-proposals, Property 64: permission keys on PostgreSQL are BIGINT and accept every valid id
// Validates: Requirements 21.40
#[test]
fn postgres_fresh_install_keys_are_bigint_and_accept_every_id() {
    run_on_postgres("_p64", false);
}

// Feature: laranas-feature-proposals, Property 64: permission keys on PostgreSQL are BIGINT and accept every valid id
// Validates: Requirements 21.40
#[test]
fn postgres_old_schema_keys_are_bigint_and_accept_every_id() {
    run_on_postgres("_p64_old", true);
}
