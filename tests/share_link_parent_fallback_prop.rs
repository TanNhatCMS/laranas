//! Property test: a file without file-level permission grants gets the
//! effective permissions of its parent folder (Requirement 6.8).
//!
//! Runs the real `share_links::file_permissions` and `permissions::folder_permissions`
//! against an in-process SQLite database migrated with the application's
//! migrations (`refresh_database`), the same approach as `quota_atomic_prop.rs`.
//! Postgres is not used.
//!
//! Each case creates a user, a parent folder and a file in it, grants a random
//! subset of `Folder.{id}.{create|read|update|delete}` through a role, optionally
//! makes the user a global admin, and adds unrelated noise grants (another file's
//! `File.*` permissions, another folder's permissions). The file has no file-level
//! grant, so the effective permissions must equal the parent folder's.
//!
//! Inputs are generated up front with a proptest `TestRunner` and checked in an
//! async loop (shrinking is not applied; a failure prints the case).

use app::models::File;
use app::services::permissions::{self, FolderPermissions};
use app::services::share_links;
use laravel::config::Env;
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;
const ACTIONS: [&str; 4] = ["create", "read", "update", "delete"];

#[derive(Debug, Clone)]
struct Case {
    /// Which of create/read/update/delete are granted on the parent folder.
    folder_grants: [bool; 4],
    /// Global admin role (admin passes every check on both sides).
    admin: bool,
    /// Grants on a different file of the same folder (must not affect this file).
    other_file_grants: [bool; 4],
    /// Grants on a different folder (must not affect this file).
    other_folder_grants: [bool; 4],
}

fn grants() -> impl Strategy<Value = [bool; 4]> {
    proptest::array::uniform4(any::<bool>())
}

fn case() -> impl Strategy<Value = Case> {
    (grants(), proptest::bool::weighted(0.15), grants(), grants()).prop_map(
        |(folder_grants, admin, other_file_grants, other_folder_grants)| Case {
            folder_grants,
            admin,
            other_file_grants,
            other_folder_grants,
        },
    )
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/share-link-fallback");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::configure()
        .replace_env(Env::from_iter([
            ("APP_ENV", "testing"),
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "share-link-fallback-test-secret-0123456789abcdef"),
            ("APP_URL", "http://localhost"),
            ("URL_SIGNER_KEY", "test-url-signer-key-0123456789abcdefghij"),
        ]))
        .refresh_database()
        .create()
}

async fn insert_user() -> laravel::Result<u64> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Fallback', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id"))
}

async fn insert_folder() -> laravel::Result<u64> {
    let name = format!("folder-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("folder id"))
}

async fn insert_file(folder_id: u64, user_id: u64) -> laravel::Result<u64> {
    let name = format!("file-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
         VALUES ({name}, 'p', 'file', '1', {folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("file id"))
}

/// Grant `{kind}.{id}.{action}` for each selected action to the user via a private role.
async fn grant(user_id: u64, kind: &str, id: u64, selected: [bool; 4]) -> laravel::Result<()> {
    let role = format!("{kind}.{id}.test-role-{user_id}");
    for (action, on) in ACTIONS.iter().zip(selected) {
        // The permission rows exist even when not granted, as in production.
        let permission = permissions::ensure_permission(&format!("{kind}.{id}.{action}")).await?;
        if on {
            let role_id = permissions::ensure_role(&role).await?;
            permissions::give_permission_to_role(role_id, permission).await?;
        }
    }
    if selected.iter().any(|on| *on) {
        permissions::assign_role(user_id, &role).await?;
    }
    Ok(())
}

fn tuple(p: &FolderPermissions) -> (bool, bool, bool, bool) {
    (p.create, p.read, p.update, p.delete)
}

async fn check_case(case: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let user_id = insert_user().await.map_err(e)?;
    let folder_id = insert_folder().await.map_err(e)?;
    let other_folder_id = insert_folder().await.map_err(e)?;
    let file_id = insert_file(folder_id, user_id).await.map_err(e)?;
    let other_file_id = insert_file(folder_id, user_id).await.map_err(e)?;

    grant(user_id, "Folder", folder_id, case.folder_grants)
        .await
        .map_err(e)?;
    grant(user_id, "Folder", other_folder_id, case.other_folder_grants)
        .await
        .map_err(e)?;
    // Other file's grants are scoped to that file only; this file has none.
    grant(user_id, "File", other_file_id, case.other_file_grants)
        .await
        .map_err(e)?;
    if case.admin {
        permissions::assign_role(user_id, "admin").await.map_err(e)?;
    }

    let file = File::find(file_id).await.map_err(e)?.expect("file exists");
    let effective = share_links::file_permissions(user_id, &file).await.map_err(e)?;
    let parent = permissions::folder_permissions(user_id, folder_id).await.map_err(e)?;
    if tuple(&effective) != tuple(&parent) {
        return Err(format!("file {:?} != folder {:?}", tuple(&effective), tuple(&parent)));
    }
    if !case.admin {
        let [c, r, u, d] = case.folder_grants;
        if tuple(&effective) != (c, r, u, d) {
            return Err(format!(
                "effective {:?} != granted {:?}",
                tuple(&effective),
                case.folder_grants
            ));
        }
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 9: File permission falls back to parent folder
#[test]
fn file_permission_falls_back_to_parent_folder() {
    let cases = cases();
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            for (n, case) in cases.iter().enumerate() {
                if let Err(message) = check_case(case).await {
                    panic!("case {n} failed: {message}\ncase: {case:#?}");
                }
            }
        }));
}

/// Example: a file-level grant takes precedence over the parent folder, so the
/// fallback only applies when no file-level grant exists.
#[test]
fn file_level_grant_overrides_parent_folder() {
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let user_id = insert_user().await.unwrap();
            let folder_id = insert_folder().await.unwrap();
            let file_id = insert_file(folder_id, user_id).await.unwrap();
            grant(user_id, "Folder", folder_id, [true, true, true, true])
                .await
                .unwrap();
            grant(user_id, "File", file_id, [false, true, false, false])
                .await
                .unwrap();
            let file = File::find(file_id).await.unwrap().unwrap();
            let effective = share_links::file_permissions(user_id, &file).await.unwrap();
            assert_eq!(tuple(&effective), (false, true, false, false));
        }));
}
