//! Fresh-install permission schema on SQLite (requirements 21.34, 21.35, 21.38).
//!
//! Every case uses its own temporary SQLite file (`DATABASE_URL=sqlite://...`),
//! never the shared `laranas_test` database. Per case:
//! 1. Migrate up to the library permission migration (before the `created_at`
//!    migration) and record `PRAGMA foreign_key_list` / `table_info` of
//!    `model_has_roles`.
//! 2. Run the remaining migrations. SQLite cannot `ADD COLUMN ... DEFAULT
//!    CURRENT_TIMESTAMP`, so the builder rebuilds the table (design A.2.17.2).
//! 3. Assert the five tables exist, `created_at` exists, `team_id` does not,
//!    and the cascading foreign keys and primary key survived the rebuild.
//!
//! A second migrate run must change nothing (idempotence).

use laravel::config::database::{ConnectionConfig, Database};
use laravel::db::AssertSqlSafe;
use laravel::db::{Connection, DatabaseManager, Migrations};
use laravel_database::db::migrations::MigrationsInternals;
use laravel_database::db::migrations::Migrator;

laravel::db::migrations!(fn migrations = "database/migrations");

/// Last migration before `add_created_at_to_model_has_roles_table`.
const LAST_BEFORE_CREATED_AT: &str = "2026_12_06_000100_create_file_contents_table";

const TABLES: &[&str] = &[
    "roles",
    "permissions",
    "model_has_permissions",
    "model_has_roles",
    "role_has_permissions",
];

const CASES: usize = 3;

fn split(all: &Migrations) -> (Migrations, Migrations) {
    let (mut old, mut new) = (Vec::new(), Vec::new());
    for (name, migration) in all.by_name() {
        if *name > *LAST_BEFORE_CREATED_AT {
            new.push(*migration);
        } else {
            old.push(*migration);
        }
    }
    assert!(!new.is_empty(), "the created_at migration must be registered");
    (Migrations::__new(1, false, old), Migrations::__new(2, false, new))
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

/// `(cid, name, type, notnull, dflt_value, pk)` rows.
async fn table_info(db: &Connection, table: &str) -> Vec<Vec<String>> {
    rows(
        db,
        &format!(
            "SELECT CAST(cid AS TEXT), name, type, CAST(\"notnull\" AS TEXT), \
             COALESCE(dflt_value, '<NULL>'), CAST(pk AS TEXT) FROM pragma_table_info('{table}') ORDER BY cid"
        ),
        6,
    )
    .await
}

/// `(seq, table, from, to, on_update, on_delete)` rows, without the volatile `id`.
async fn foreign_keys(db: &Connection, table: &str) -> Vec<Vec<String>> {
    let mut out = rows(
        db,
        &format!(
            "SELECT CAST(seq AS TEXT), \"table\", \"from\", COALESCE(\"to\", '<NULL>'), on_update, on_delete \
             FROM pragma_foreign_key_list('{table}')"
        ),
        6,
    )
    .await;
    out.sort();
    out
}

async fn check_case(db: &Connection, all: &Migrations) -> Result<(), String> {
    let (old, new) = split(all);
    Migrator {
        connection: db.clone(),
        migrations: &old,
    }
    .migrate(|_| {})
    .await
    .map_err(|e| format!("old migrations failed: {e:?}"))?;

    if db
        .schema()
        .has_column("model_has_roles", "created_at")
        .await
        .map_err(|e| format!("{e:?}"))?
    {
        return Err("created_at must not exist before the created_at migration".into());
    }
    let info_before = table_info(db, "model_has_roles").await;
    let fks_before = foreign_keys(db, "model_has_roles").await;
    if fks_before.is_empty() {
        return Err("model_has_roles has no foreign keys before the rebuild".into());
    }

    let ran = Migrator {
        connection: db.clone(),
        migrations: &new,
    }
    .migrate(|_| {})
    .await
    .map_err(|e| format!("new migrations failed: {e:?}"))?;
    if ran == 0 {
        return Err("no new migration ran".into());
    }

    for table in TABLES {
        if !db.schema().has_table(*table).await.map_err(|e| format!("{e:?}"))? {
            return Err(format!("table `{table}` is missing"));
        }
    }
    let has = |column| async move {
        db.schema()
            .has_column("model_has_roles", column)
            .await
            .map_err(|e| format!("{e:?}"))
    };
    if !has("created_at").await? {
        return Err("model_has_roles.created_at is missing".into());
    }
    if has("team_id").await? {
        return Err("model_has_roles.team_id must not exist".into());
    }

    let fks_after = foreign_keys(db, "model_has_roles").await;
    if fks_before != fks_after {
        return Err(format!(
            "foreign keys changed\n before: {fks_before:?}\n after:  {fks_after:?}"
        ));
    }
    if !fks_after.iter().all(|fk| fk[5] == "CASCADE") {
        return Err(format!("foreign keys are not cascading: {fks_after:?}"));
    }

    let info_after = table_info(db, "model_has_roles").await;
    let without_created_at: Vec<_> = info_after.iter().filter(|c| c[1] != "created_at").cloned().collect();
    if without_created_at != info_before {
        return Err(format!(
            "table_info changed for existing columns\n before: {info_before:?}\n after:  {info_after:?}"
        ));
    }
    let pk = |info: &[Vec<String>]| -> Vec<(String, String)> {
        let mut pk: Vec<_> = info
            .iter()
            .filter(|c| c[5] != "0")
            .map(|c| (c[5].clone(), c[1].clone()))
            .collect();
        pk.sort();
        pk
    };
    let pk_after = pk(&info_after);
    if pk_after.is_empty() || pk_after != pk(&info_before) {
        return Err(format!(
            "primary key not preserved: {:?} vs {pk_after:?}",
            pk(&info_before)
        ));
    }
    let created_at = info_after.iter().find(|c| c[1] == "created_at").expect("created_at");
    if !created_at[4].to_ascii_uppercase().contains("CURRENT_TIMESTAMP") {
        return Err(format!("created_at default is not CURRENT_TIMESTAMP: {created_at:?}"));
    }

    // Idempotence: a second run applies nothing and changes nothing.
    let again = Migrator {
        connection: db.clone(),
        migrations: all,
    }
    .migrate(|_| {})
    .await
    .map_err(|e| format!("second run failed: {e:?}"))?;
    if again != 0 {
        return Err(format!("second run applied {again} migrations"));
    }
    if table_info(db, "model_has_roles").await != info_after || foreign_keys(db, "model_has_roles").await != fks_after {
        return Err("second run changed model_has_roles".into());
    }
    Ok(())
}

fn manager() -> DatabaseManager {
    DatabaseManager::new(&Database::default(), env!("CARGO_MANIFEST_DIR"))
}

fn sqlite_url(path: &std::path::Path) -> String {
    format!(
        "sqlite://{}?mode=rwc&journal_mode=memory&synchronous=off",
        path.to_string_lossy().replace('\\', "/")
    )
}

async fn run_cases() {
    let all = migrations();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-schema-sqlite");
    std::fs::create_dir_all(&dir).expect("temp dir");
    for n in 0..CASES {
        let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
        let db = manager()
            .connect(ConnectionConfig::new(sqlite_url(&path)))
            .expect("sqlite connection");
        let result = check_case(&db, &all).await;
        drop(db);
        if let Err(message) = result {
            panic!("SQLite case {n} failed: {message}");
        }
    }
}

/// The permission migration reads `PermissionConfig` from the application
/// config, so cases run inside a booted application scope (`PERMISSION_TEAMS=false`).
/// The scope's own database is a throwaway SQLite file that is never queried.
fn in_application<F>(run: F)
where
    F: AsyncFnOnce(),
{
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-schema-sqlite");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let scope_db = dir.join(format!("scope-{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", scope_db.to_string_lossy().replace('\\', "/"));
    let app = app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "permissions-schema-sqlite-test-secret-0123456789"),
            ("PERMISSION_TEAMS", "false"),
        ])
        .create();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || run().await));
}

// Feature: laranas-feature-proposals, Property 56: fresh SQLite install has the five tables, created_at, no team_id
#[test]
fn sqlite_fresh_install_schema_and_rebuild_preserve_keys() {
    in_application(async || run_cases().await);
}
