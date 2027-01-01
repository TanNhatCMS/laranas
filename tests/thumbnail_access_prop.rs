//! Property test: thumbnail access mirrors source file access (Req 10.2).
//!
//! Runs the authenticated handler `POST /api/v1/file/thumbnail` against an
//! in-process SQLite database migrated with the application's migrations and a
//! faked `local` disk (`storage::fake`), the same approach as
//! `file_version_access_prop.rs`. Postgres is not used.
//!
//! Each case builds a folder (real `Folder.{id}.*` roles) and an image file,
//! optionally with a stored thumbnail, then picks an actor and a target:
//! - a nonexistent file id: 404;
//! - an existing file: actors with read access on the file's folder (global
//!   admin, folder admin/editor/viewer) get 200; actors without it (no role,
//!   admin of an unrelated folder) get 403, with or without a thumbnail.

use app::models::User;
use app::services::access_grants;
use app::services::permissions;
use app::services::thumbnails::thumbnail_path;
use laravel::db;
use laravel::storage::{self, Bytes};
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
    has_thumbnail: bool,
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
        .prop_map(|(actor, file_exists, has_thumbnail)| Case {
            actor,
            file_exists,
            has_thumbnail,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/thumbnail-access");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "thumbnail-access-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Thumb', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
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

async fn insert_image(name: &str, folder_id: u64, user_id: u64) -> laravel::Result<u64> {
    let path = format!("files/{name}.png");
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
         VALUES ({name}, {path}, 'image', '10', {folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("file id"))
}

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let tag = uuid::Uuid::new_v4();
    let owner = insert_user().await.map_err(e)?;
    let actor = insert_user().await.map_err(e)?;
    let folder = insert_folder(&format!("folder-{tag}")).await.map_err(e)?;
    let unrelated = insert_folder(&format!("other-{tag}")).await.map_err(e)?;
    let file = insert_image(&format!("img-{tag}"), folder, owner.id).await.map_err(e)?;

    if c.has_thumbnail {
        storage::put(&thumbnail_path(file), Bytes::from_static(b"\x89PNG-fake"))
            .await
            .map_err(e)?;
    }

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
    let response = app
        .post("/api/v1/file/thumbnail")
        .acting_as(&actor)
        .json(serde_json::json!({ "id": target }))
        .await;
    let status = response.status().as_u16();

    let expected = if !c.file_exists {
        404
    } else if matches!(c.actor, Actor::Nobody | Actor::OtherFolderAdmin) {
        403
    } else {
        200
    };
    if status != expected {
        return Err(format!("{:?}: status {status}, expected {expected}", c.actor));
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 29: Thumbnail access mirrors source file access
#[test]
fn thumbnail_access_mirrors_source_file_access() {
    let cases = cases();
    let app = application();
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let _disk = storage::fake("local").expect("fake local disk");
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(&handle, c).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
