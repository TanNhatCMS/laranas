//! Property test: a file has the permissions of its parent folder, raised by a
//! relation granted on the file itself (Requirement 6.8, adapted to relations).
//!
//! Runs the real `access_grants::file_permissions` against an in-process SQLite
//! database migrated with the application's migrations (`refresh_database`), the
//! same approach as `quota_atomic_prop.rs`. Postgres is not used.
//!
//! Each case creates a user, a parent folder and a file in it, grants a random
//! relation on the folder and on the file, optionally makes the user a global
//! admin, and adds unrelated noise grants (another file of the same folder,
//! another folder).
//!
//! Inputs are generated up front with a proptest `TestRunner` and checked in an
//! async loop (shrinking is not applied; a failure prints the case).

use app::models::File;
use app::services::access_grants::{self, FolderPermissions, Object, Relation};
use app::services::permissions;
use laravel::config::Env;
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct Case {
    on_folder: Option<Relation>,
    on_file: Option<Relation>,
    /// Global admin role (passes every check).
    admin: bool,
    /// Relation on a different file of the same folder (must not affect this file).
    on_other_file: Option<Relation>,
    /// Relation on a different folder (must not affect this file).
    on_other_folder: Option<Relation>,
}

fn relation() -> impl Strategy<Value = Option<Relation>> {
    prop_oneof![
        Just(None),
        Just(Some(Relation::Viewer)),
        Just(Some(Relation::Editor)),
        Just(Some(Relation::Admin)),
    ]
}

fn case() -> impl Strategy<Value = Case> {
    (
        relation(),
        relation(),
        proptest::bool::weighted(0.15),
        relation(),
        relation(),
    )
        .prop_map(|(on_folder, on_file, admin, on_other_file, on_other_folder)| Case {
            on_folder,
            on_file,
            admin,
            on_other_file,
            on_other_folder,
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

fn tuple(p: &FolderPermissions) -> (bool, bool, bool, bool) {
    (p.create, p.read, p.update, p.delete)
}

async fn check_case(case: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let user_id = insert_user().await.map_err(e)?;
    let owner_id = insert_user().await.map_err(e)?;
    let folder_id = insert_folder().await.map_err(e)?;
    let other_folder_id = insert_folder().await.map_err(e)?;
    let file_id = insert_file(folder_id, owner_id).await.map_err(e)?;
    let other_file_id = insert_file(folder_id, owner_id).await.map_err(e)?;

    for (object, relation) in [
        (Object::Folder(folder_id), case.on_folder),
        (Object::File(file_id), case.on_file),
        (Object::Folder(other_folder_id), case.on_other_folder),
        (Object::File(other_file_id), case.on_other_file),
    ] {
        if let Some(relation) = relation {
            access_grants::add(object, user_id, relation).await.map_err(e)?;
        }
    }
    if case.admin {
        permissions::assign_role(user_id, "admin").await.map_err(e)?;
    }

    let file = File::find(file_id).await.map_err(e)?.expect("file exists");
    let effective = access_grants::file_permissions(user_id, &file).await.map_err(e)?;
    let expected = if case.admin {
        (true, true, true, true)
    } else {
        match case.on_folder.max(case.on_file) {
            None => (false, false, false, false),
            Some(Relation::Viewer) => (false, true, false, false),
            Some(Relation::Editor) => (true, true, true, false),
            Some(Relation::Admin) => (true, true, true, true),
        }
    };
    if tuple(&effective) != expected {
        return Err(format!("effective {:?} != expected {expected:?}", tuple(&effective)));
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
