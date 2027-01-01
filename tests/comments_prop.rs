//! Property test: comments are recorded with author, file and time (Req 12.1).
//!
//! Runs `POST /api/v1/comments/create` and `POST /api/v1/comments` against an
//! in-process SQLite database migrated with the application's migrations (same
//! approach as `file_version_access_prop.rs`). Postgres is not used.
//!
//! Each case builds a folder and a file, gives the author read rights on it
//! (global admin, folder admin, editor or viewer), and posts a generated body.
//! The stored comment must carry the author's id, the file's id, the trimmed
//! body and a creation timestamp, and must appear in the file's comment list.

use app::models::User;
use app::services::access_grants::{self, Object, Relation};
use app::services::permissions;
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone, Copy)]
enum Actor {
    GlobalAdmin,
    FolderAdmin,
    FolderEditor,
    FolderViewer,
}

#[derive(Debug, Clone)]
struct Case {
    actor: Actor,
    /// Body with a guaranteed non-blank core and optional surrounding blanks.
    core: String,
    lead: String,
    trail: String,
}

fn case() -> impl Strategy<Value = Case> {
    (
        prop_oneof![
            Just(Actor::GlobalAdmin),
            Just(Actor::FolderAdmin),
            Just(Actor::FolderEditor),
            Just(Actor::FolderViewer),
        ],
        // Starts and ends with a non-space character; no leading/trailing blanks.
        "[A-Za-z0-9ÀÉđ😀][A-Za-z0-9 .,!?@_\\-ÀÉđ😀]{0,198}[A-Za-z0-9]",
        "[ \\t\\n]{0,3}",
        "[ \\t\\n]{0,3}",
    )
        .prop_map(|(actor, core, lead, trail)| Case {
            actor,
            core,
            lead,
            trail,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/comments-prop");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "comments-prop-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Commenter', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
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
    Ok(db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("file id"))
}

async fn post(app: &Application, uri: &str, actor: &User, body: serde_json::Value) -> (u16, serde_json::Value) {
    let response = app.post(uri).acting_as(actor).json(body).await;
    let status = response.status().as_u16();
    (status, response.json())
}

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let tag = uuid::Uuid::new_v4();
    let owner = insert_user().await.map_err(e)?;
    let author = insert_user().await.map_err(e)?;
    let folder = insert_folder(&format!("folder-{tag}")).await.map_err(e)?;
    let file = insert_file(&format!("file-{tag}"), folder, owner.id).await.map_err(e)?;
    let relation = match c.actor {
        Actor::GlobalAdmin => None,
        Actor::FolderAdmin => Some(Relation::Admin),
        Actor::FolderEditor => Some(Relation::Editor),
        Actor::FolderViewer => Some(Relation::Viewer),
    };
    match relation {
        None => permissions::assign_role(author.id, "admin").await,
        Some(relation) => access_grants::add(Object::Folder(folder), author.id, relation).await,
    }
    .map_err(e)?;

    let sent = format!("{}{}{}", c.lead, c.core, c.trail);
    let (status, json) = post(
        app,
        "/api/v1/comments/create",
        &author,
        serde_json::json!({ "file_id": file, "body": sent }),
    )
    .await;
    if status != 200 {
        return Err(format!("{:?} create: status {status} ({json})", c.actor));
    }
    let created = &json["data"]["comment"];
    if created["user"]["id"].as_u64() != Some(author.id) {
        return Err(format!("author mismatch: {created}"));
    }
    if created["user"]["username"].as_str() != Some(author.username.as_str()) {
        return Err(format!("author username mismatch: {created}"));
    }
    if created["file_id"].as_u64() != Some(file) {
        return Err(format!("file mismatch: {created}"));
    }
    if created["body"].as_str() != Some(c.core.as_str()) {
        return Err(format!("body mismatch: sent {sent:?}, got {created}"));
    }
    if created["created_at"].is_null() || created["created_at"].as_str().is_some_and(str::is_empty) {
        return Err(format!("missing created_at: {created}"));
    }
    let id = created["id"].as_u64().ok_or_else(|| format!("missing id: {created}"))?;

    // Stored row: author, file, body and creation time are persisted.
    let row = db::query!("SELECT user_id, file_id, body, created_at FROM comments WHERE id = {id}")
        .select()
        .await
        .map_err(e)?;
    let [row] = row.as_slice() else {
        return Err(format!("expected exactly one stored comment {id}, got {}", row.len()));
    };
    let stored_user: u64 = row.try_get("user_id").map_err(e)?;
    let stored_file: u64 = row.try_get("file_id").map_err(e)?;
    let stored_body: String = row.try_get("body").map_err(e)?;
    let stored_at: Option<String> = row.try_get("created_at").ok();
    if stored_user != author.id || stored_file != file || stored_body != c.core {
        return Err(format!(
            "stored row mismatch: {stored_user} {stored_file} {stored_body:?}"
        ));
    }
    if stored_at.as_deref().is_some_and(str::is_empty) {
        return Err("stored created_at is empty".into());
    }

    // The comment is listed for the file with the same author and time.
    let (list_status, list_json) = post(app, "/api/v1/comments", &author, serde_json::json!({ "file_id": file })).await;
    if list_status != 200 {
        return Err(format!("list: status {list_status} ({list_json})"));
    }
    let listed = list_json["data"]["comments"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["id"].as_u64() == Some(id)))
        .ok_or_else(|| format!("comment {id} not listed: {list_json}"))?;
    if listed["user"]["id"] != created["user"]["id"]
        || listed["file_id"] != created["file_id"]
        || listed["body"] != created["body"]
        || listed["created_at"].is_null()
    {
        return Err(format!("listed comment differs: {listed} vs {created}"));
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 40: Comments are recorded with author, file and time
#[test]
fn comments_are_recorded_with_author_file_and_time() {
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
