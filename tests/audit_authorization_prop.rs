//! Property test: the audit log is admin-only (Req 12.6).
//!
//! Calls the real `POST /api/v1/admin/audit-log` handler against an in-process
//! SQLite database migrated with the application's migrations (Postgres is not
//! used). Every non-admin actor (no role, folder admin, folder editor/viewer,
//! other-folder admin, with or without arbitrary filters) must get HTTP 403 and
//! no activity data; a global admin (control) must not get 403.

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
    Nobody,
    FolderAdmin,
    FolderEditor,
    FolderViewer,
    GlobalAdmin,
}

#[derive(Debug, Clone)]
struct Case {
    actor: Actor,
    with_filters: bool,
    page: u32,
    per_page: u32,
}

fn case() -> impl Strategy<Value = Case> {
    (
        prop_oneof![
            4 => Just(Actor::Nobody),
            4 => Just(Actor::FolderAdmin),
            4 => Just(Actor::FolderEditor),
            4 => Just(Actor::FolderViewer),
            1 => Just(Actor::GlobalAdmin),
        ],
        any::<bool>(),
        1u32..5,
        1u32..100,
    )
        .prop_map(|(actor, with_filters, page, per_page)| Case {
            actor,
            with_filters,
            page,
            per_page,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/audit-authorization");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "audit-authorization-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Audit', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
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

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let actor = insert_user().await.map_err(e)?;
    let folder = insert_folder(&format!("audit-{}", uuid::Uuid::new_v4()))
        .await
        .map_err(e)?;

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
    }

    let body = if c.with_filters {
        serde_json::json!({
            "actor_id": actor.id,
            "subject_type": "folder",
            "subject_id": folder,
            "page": c.page,
            "per_page": c.per_page,
        })
    } else {
        serde_json::json!({})
    };
    let response = app.post("/api/v1/admin/audit-log").acting_as(&actor).json(body).await;
    let status = response.status().as_u16();
    let json: serde_json::Value = response.json();

    if c.actor == Actor::GlobalAdmin {
        if status == 403 {
            return Err(format!("admin got 403: {json}"));
        }
        return Ok(());
    }
    if status != 403 {
        return Err(format!("{:?} got status {status}, expected 403 ({json})", c.actor));
    }
    if json.get("data").is_some_and(|d| !d.is_null()) || json.get("items").is_some() {
        return Err(format!("403 body carries data: {json}"));
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 45: Audit log is admin-only
#[test]
fn audit_log_is_admin_only() {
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
