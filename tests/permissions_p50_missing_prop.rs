//! Property 50: `remove_role` and the lookup functions never error when the
//! role or permission does not exist, or is not assigned (Requirement 21.8).
//!
//! Runs on a temporary SQLite database, through the facade and the `library` module.
//! Names are random and include dotted `Folder.N.x` shapes; the seeded rows
//! use hyphenated names, which the generators cannot produce, so generated
//! names never exist. A seeded role that is not assigned to the user is
//! covered too.

use app::models::User;
use app::services::permissions::{self, library};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 40;
const SEED_ROLES: [&str; 2] = ["seed-role-a", "seed-role-b"];
const SEED_PERMISSION: &str = "seed-permission";

fn library_app() -> Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-p50");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!(
        "sqlite://{}?mode=rwc&journal_mode=memory&synchronous=off",
        path.to_string_lossy().replace('\\', "/")
    );
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "permissions-p50-test-secret-0123456789abcdef"),
            ("PERMISSION_TEAMS", "false"),
        ])
        .create()
}

/// Names that never match a seeded row: the seeded names contain `-`.
fn missing_name() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-zA-Z0-9_]{1,12}",
        "Folder\\.[0-9]{1,6}\\.[a-z]{1,8}",
        "[a-z]{1,4}\\.[a-z0-9]{1,4}\\.[a-z0-9.]{0,6}",
    ]
}

/// `(user index, role name, permission name)`.
fn cases() -> Vec<(usize, String, String)> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = (0usize..3, missing_name(), missing_name());
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

async fn table_counts() -> laravel::Result<Vec<i64>> {
    Ok(vec![
        db::query!("SELECT COUNT(*) FROM roles")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
        db::query!("SELECT COUNT(*) FROM permissions")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
        db::query!("SELECT COUNT(*) FROM model_has_roles")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
        db::query!("SELECT COUNT(*) FROM model_has_permissions")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
        db::query!("SELECT COUNT(*) FROM role_has_permissions")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
    ])
}

async fn user_roles(users: &[User]) -> laravel::Result<Vec<Vec<String>>> {
    let mut out = Vec::new();
    for user in users {
        let mut names = permissions::role_names(user.id).await?;
        names.sort();
        out.push(names);
    }
    Ok(out)
}

async fn run() -> laravel::Result<()> {
    let mut users = Vec::new();
    for i in 0..3 {
        users.push(
            create!(User {
                name: "Nguoi Dung",
                username: format!("p50-user-{i}"),
                password: "password",
            })
            .await?,
        );
    }
    for role in SEED_ROLES {
        permissions::ensure_role(role).await?;
    }
    permissions::ensure_permission(SEED_PERMISSION).await?;
    // Only the first user holds the first seeded role.
    permissions::assign_role(users[0].id, SEED_ROLES[0]).await?;

    let counts = table_counts().await?;
    let roles = user_roles(&users).await?;

    for (n, (index, role, permission)) in cases().into_iter().enumerate() {
        let id = users[index].id;
        let ctx = format!("case {n}: user {id}, role `{role}`, permission `{permission}`");

        // Facade and the library module.
        permissions::remove_role(id, &role)
            .await
            .map_err(|e| ctx_err(&ctx, e))?;
        library::remove_role(id, &role).await.map_err(|e| ctx_err(&ctx, e))?;
        assert!(!library::has_role(id, &role).await?, "{ctx}");
        assert!(!library::has_permission(id, &permission).await?, "{ctx}");
        assert_eq!(library::role_id_by_name(&role).await?, None, "{ctx}");
        assert_eq!(library::permission_id_by_name(&permission).await?, None, "{ctx}");
        assert!(library::users_with_role(&role).await?.is_empty(), "{ctx}");
        assert_eq!(library::count_users_with_role(&role).await?, 0, "{ctx}");
        assert!(!permissions::has_role(id, &role).await?, "{ctx}");
        assert!(!permissions::has_permission(id, &permission).await?, "{ctx}");
        assert_eq!(permissions::role_id_by_name(&role).await?, None, "{ctx}");
        assert_eq!(permissions::permission_id_by_name(&permission).await?, None, "{ctx}");
        assert!(permissions::users_with_role(&role).await?.is_empty(), "{ctx}");
        assert_eq!(permissions::count_users_with_role(&role).await?, 0, "{ctx}");

        // An existing role that is not assigned to this user.
        let unassigned = if index == 0 { SEED_ROLES[1] } else { SEED_ROLES[0] };
        permissions::remove_role(id, unassigned)
            .await
            .map_err(|e| ctx_err(&ctx, e))?;

        assert_eq!(table_counts().await?, counts, "{ctx}: table counts changed");
        assert_eq!(user_roles(&users).await?, roles, "{ctx}: assignments changed");
    }
    Ok(())
}

fn ctx_err(ctx: &str, error: laravel::Error) -> laravel::Error {
    panic!("{ctx}: unexpected error {error:?}")
}

// Feature: laranas-feature-proposals, Property 50: remove_role and lookups do not error for missing or unassigned roles
#[laravel::test(app = library_app)]
async fn library_missing_roles_and_permissions_never_error(_app: Application) -> laravel::Result<()> {
    run().await
}
