//! Property test: version access is gated like the file itself (Req 7.6).
//!
//! Runs the authenticated handlers `POST /api/v1/file/versions` and
//! `POST /api/v1/file/versions/restore` against an in-process SQLite database
//! migrated with the application's migrations (same approach as
//! `share_link_manage_auth_prop.rs`). Postgres is not used.
//!
//! Each case builds a folder (with the real `Folder.{id}.*` roles and
//! permissions) and a file with one version row, then picks an actor and a
//! target:
//! - a nonexistent file id: list and restore must both return 404;
//! - an existing file: actors without read access (no role, admin of an
//!   unrelated folder) get 403 on list and restore; a viewer may list but gets
//!   403 on restore (restore needs edit rights); editors, folder admins and
//!   global admins are never refused with 403 on either.
//!
//! Refused requests must not change any `file_versions` row.

use app::models::User;
use app::services::access_grants;
use app::services::permissions;
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Actor {
    GlobalAdmin,
    FolderAdmin,
    FolderEditor,
    FolderViewer,
    Nobody,
    OtherFolderAdmin,
}

#[derive(Debug, Clone)]
struct Case {
    actor: Actor,
    file_exists: bool,
    /// Whether the (existing) file's version number is the stored one.
    real_version: bool,
}

fn case() -> impl Strategy<Value = Case> {
    (
        prop_oneof![
            Just(Actor::GlobalAdmin),
            Just(Actor::FolderAdmin),
            Just(Actor::FolderEditor),
            Just(Actor::FolderViewer),
            Just(Actor::Nobody),
            Just(Actor::OtherFolderAdmin),
        ],
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(actor, file_exists, real_version)| Case {
            actor,
            file_exists,
            real_version,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/file-version-access");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "file-version-access-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Version', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id");
    Ok(User::find(id).await?.expect("user"))
}

async fn insert_folder(name: &str) -> laravel::Result<u64> {
    db::query!(
        "INSERT INTO folders (name, created_at, updated_at) \
         VALUES ({name}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("folder id");
    Ok(id)
}

async fn insert_file(name: &str, folder_id: u64, user_id: u64) -> laravel::Result<u64> {
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
         VALUES ({name}, 'p', 'file', '10', {folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("file id");
    db::query!(
        "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by) \
         VALUES ({id}, 1, '5', 'h', 'versions/none/1', {user_id})"
    )
    .insert()
    .await?;
    Ok(id)
}

async fn post(app: &Application, uri: &str, actor: &User, body: serde_json::Value) -> (u16, serde_json::Value) {
    let response = app.post(uri).acting_as(actor).json(body).await;
    let status = response.status().as_u16();
    (status, response.json())
}

async fn snapshot(file_id: u64) -> Result<Vec<(u64, i64, i64)>, String> {
    let rows = db::query!("SELECT id, version_number, size FROM file_versions WHERE file_id = {file_id} ORDER BY id")
        .select()
        .await
        .map_err(|e| format!("{e:?}"))?;
    let mut out = Vec::new();
    for row in rows {
        let id: u64 = row.try_get("id").map_err(|e| format!("{e:?}"))?;
        let number: i64 = row.try_get("version_number").map_err(|e| format!("{e:?}"))?;
        let size: i64 = row.try_get("size").map_err(|e| format!("{e:?}"))?;
        out.push((id, number, size));
    }
    Ok(out)
}

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let tag = uuid::Uuid::new_v4();
    let owner = insert_user().await.map_err(e)?;
    let actor = insert_user().await.map_err(e)?;
    let folder = insert_folder(&format!("folder-{tag}")).await.map_err(e)?;
    let unrelated = insert_folder(&format!("other-{tag}")).await.map_err(e)?;
    let file = insert_file(&format!("file-{tag}"), folder, owner.id).await.map_err(e)?;

    match c.actor {
        Actor::Nobody => {}
        Actor::GlobalAdmin => permissions::assign_role(actor.id, "admin").await.map_err(e)?,
        Actor::FolderAdmin => access_grants::add(
            access_grants::Object::Folder(folder),
            actor.id,
            access_grants::Relation::Admin,
        )
        .await
        .map_err(e)?,
        Actor::FolderEditor => access_grants::add(
            access_grants::Object::Folder(folder),
            actor.id,
            access_grants::Relation::Editor,
        )
        .await
        .map_err(e)?,
        Actor::FolderViewer => access_grants::add(
            access_grants::Object::Folder(folder),
            actor.id,
            access_grants::Relation::Viewer,
        )
        .await
        .map_err(e)?,
        Actor::OtherFolderAdmin => access_grants::add(
            access_grants::Object::Folder(unrelated),
            actor.id,
            access_grants::Relation::Admin,
        )
        .await
        .map_err(e)?,
    }

    let target = if c.file_exists { file } else { file + 1_000_000 };
    // A nonexistent version number never touches storage, so authorized
    // restores stay side-effect free (they answer 404, not 403).
    let version_number = if c.real_version { 1 } else { 999 };
    let before = snapshot(file).await?;

    let (list_status, list_json) = post(
        app,
        "/api/v1/file/versions",
        &actor,
        serde_json::json!({ "id": target }),
    )
    .await;
    let (restore_status, restore_json) = post(
        app,
        "/api/v1/file/versions/restore",
        &actor,
        serde_json::json!({ "id": target, "version_number": version_number }),
    )
    .await;

    if !c.file_exists {
        for (name, status, json) in [
            ("list", list_status, &list_json),
            ("restore", restore_status, &restore_json),
        ] {
            if status != 404 {
                return Err(format!(
                    "{:?} {name} on missing file: status {status}, expected 404 ({json})",
                    c.actor
                ));
            }
        }
        return Ok(());
    }

    let can_read = !matches!(c.actor, Actor::Nobody | Actor::OtherFolderAdmin);
    let can_edit = can_read && c.actor != Actor::FolderViewer;

    if can_read {
        if list_status == 403 || list_status == 404 {
            return Err(format!("{:?} list refused with {list_status}: {list_json}", c.actor));
        }
        if list_status != 200 {
            return Err(format!(
                "{:?} list: status {list_status}, expected 200 ({list_json})",
                c.actor
            ));
        }
    } else {
        if list_status != 403 {
            return Err(format!(
                "{:?} list: status {list_status}, expected 403 ({list_json})",
                c.actor
            ));
        }
        if list_json.to_string().contains("content_hash") {
            return Err(format!("list 403 body leaks version data: {list_json}"));
        }
    }

    if can_edit {
        if restore_status == 403 {
            return Err(format!("{:?} restore refused with 403: {restore_json}", c.actor));
        }
    } else {
        if restore_status != 403 {
            return Err(format!(
                "{:?} restore: status {restore_status}, expected 403 ({restore_json})",
                c.actor
            ));
        }
        if snapshot(file).await? != before {
            return Err("a 403 restore changed file_versions".into());
        }
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 15: Version access is gated like the file itself
#[test]
fn version_access_is_gated_like_the_file_itself() {
    let cases = cases();
    let app = application();
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(&handle, c).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
