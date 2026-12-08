//! Fresh-install permission schema on PostgreSQL (Task 3.22, design A.2.17).
//!
//! `#[laravel::test]` boots `app::testing::create()`, whose `refresh_database`
//! runs every migration in `database/migrations` (the 2024_07_18_205049 body
//! calls `spatie_permission::migrate`, then 2026_12_06_000200 adds
//! `model_has_roles.created_at`) before the test body runs.
//!
//! Ordering of the provider's `.config(...)` (A.2.17.4), read in
//! `laravel-rust` 0.2.0 `src/foundation/mod.rs`: `ApplicationBuilder::try_create`
//! calls `read_config`, which runs every provider's `config` hook (so
//! `PermissionConfig::from_env` is installed) before `register`/`assemble`
//! build the application. Migrations only run afterwards: from
//! `DatabaseServiceProvider::boot` (`src/db/provider.rs`, `refresh_database`)
//! or from the `migrate` command. `cargo run -- migrate` goes through
//! `app::configure().run()` -> `try_create`, and `app::testing::create()`
//! through `configure().create()` -> `try_create`, so both paths read the
//! same, already filled `Config`. The test checks that outcome at runtime:
//! the config the migrations saw has `PermissionConfig { teams: false }` and
//! no table got a `team_id` column.

use app::models::User;
use app::services::permissions;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use spatie_permission::PermissionConfig;

const TABLES: [&str; 5] = [
    "permissions",
    "roles",
    "role_has_permissions",
    "model_has_roles",
    "model_has_permissions",
];

/// `DATABASE_URL` as the app sees it: the process environment wins over `.env.testing`.
fn database_url() -> String {
    std::env::var("DATABASE_URL").ok().unwrap_or_else(|| {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".env.testing");
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .find_map(|line| line.trim().strip_prefix("DATABASE_URL=").map(|v| v.trim().to_string()))
            .unwrap_or_default()
    })
}

async fn column_exists(table: &str, column: &str) -> laravel::Result<bool> {
    let n = db::query!(
        "SELECT COUNT(*) FROM information_schema.columns \
         WHERE table_schema = current_schema() AND table_name = {table} AND column_name = {column}"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    Ok(n > 0)
}

/// Number of `ON DELETE CASCADE` foreign keys from `table.column` to `parent.id`.
async fn cascade_fk(table: &str, column: &str, parent: &str) -> laravel::Result<i64> {
    Ok(db::query!(
        "SELECT COUNT(*) FROM pg_constraint c \
         JOIN pg_class t ON t.oid = c.conrelid \
         JOIN pg_class p ON p.oid = c.confrelid \
         JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = c.conkey[1] \
         JOIN pg_attribute pa ON pa.attrelid = c.confrelid AND pa.attnum = c.confkey[1] \
         WHERE c.contype = 'f' AND c.confdeltype = 'c' AND array_length(c.conkey, 1) = 1 \
           AND t.relnamespace = current_schema()::regnamespace \
           AND t.relname = {table} AND a.attname = {column} \
           AND p.relname = {parent} AND pa.attname = 'id'"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0))
}

/// Number of unique constraints/indexes on `table` covering exactly `(name, guard_name)`.
async fn unique_name_guard(table: &str) -> laravel::Result<i64> {
    Ok(db::query!(
        "SELECT COUNT(*) FROM pg_index i \
         JOIN pg_class t ON t.oid = i.indrelid \
         WHERE i.indisunique AND NOT i.indisprimary \
           AND t.relnamespace = current_schema()::regnamespace AND t.relname = {table} \
           AND i.indnatts = 2 \
           AND (SELECT array_agg(a.attname::text ORDER BY a.attname) FROM pg_attribute a \
                WHERE a.attrelid = i.indrelid AND a.attnum = ANY(i.indkey)) \
               = ARRAY['guard_name', 'name']"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0))
}

/// **Validates: Requirements 21.32, 21.33, 21.34, 21.37, 21.38**
#[laravel::test]
async fn fresh_install_has_library_schema_with_created_at(_app: Application) -> laravel::Result<()> {
    let url = database_url();
    assert!(
        url.starts_with("postgres"),
        "DATABASE_URL must be PostgreSQL, got `{url}`"
    );
    let version = db::query!("SELECT version()")
        .scalar::<String>()
        .await?
        .unwrap_or_default();
    assert!(version.starts_with("PostgreSQL"), "connected server is `{version}`");

    // The provider's `.config(...)` ran before the migrations of this app.
    let config = laravel::config().get::<PermissionConfig>().cloned();
    let config = config.expect("PermissionConfig is registered by the spatie provider");
    assert!(!config.teams, "PERMISSION_TEAMS must be false");

    for table in TABLES {
        let n = db::query!(
            "SELECT COUNT(*) FROM information_schema.tables \
             WHERE table_schema = current_schema() AND table_name = {table}"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        assert_eq!(n, 1, "table `{table}` must exist");
        assert!(
            !column_exists(table, "team_id").await?,
            "`{table}` must not have `team_id`"
        );
    }
    assert!(column_exists("model_has_roles", "created_at").await?);
    let team_columns = db::query!(
        "SELECT COUNT(*) FROM information_schema.columns \
         WHERE table_schema = current_schema() AND column_name = 'team_id'"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    assert_eq!(team_columns, 0, "no table may have `team_id`");

    for (table, column, parent) in [
        ("role_has_permissions", "role_id", "roles"),
        ("role_has_permissions", "permission_id", "permissions"),
        ("model_has_roles", "role_id", "roles"),
        ("model_has_permissions", "permission_id", "permissions"),
    ] {
        assert_eq!(
            cascade_fk(table, column, parent).await?,
            1,
            "`{table}.{column}` must reference `{parent}.id` with ON DELETE CASCADE"
        );
    }
    for table in ["roles", "permissions"] {
        assert_eq!(
            unique_name_guard(table).await?,
            1,
            "`{table}` must be unique on (name, guard_name)"
        );
    }

    let user = create!(User {
        name: "Schema",
        username: "schema-check",
        password: "password",
    })
    .await?;
    permissions::assign_role(user.id, "admin").await?;
    let roles = permissions::roles_with_created_at(user.id).await?;
    let admin = roles
        .iter()
        .find(|(name, _)| name == "admin")
        .expect("admin role assigned");
    assert!(admin.1.is_some(), "assign_role must write a non-null created_at");
    Ok(())
}
