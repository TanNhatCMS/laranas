//! Property test: the Starred view shows only the user's own accessible stars (Req 9.2).
//!
//! Runs `POST /api/v1/starred` (handler `drive::starred`, service
//! `DriveViews::starred`) against an in-process SQLite database migrated with
//! the application's migrations, the same approach as
//! `share_link_manage_auth_prop.rs`. Postgres is not used.
//!
//! Each case builds three folders with two files each. The actor gets a random
//! role (none/viewer/editor/admin) on each folder, or is a global admin. Items
//! are randomly soft-deleted. A second user and the actor star random items.
//! The response must be exactly the actor's own stars on items that are still
//! accessible (folder alive and readable, file alive in such a folder).

use std::collections::BTreeSet;

use app::models::{Folder, User};
use app::services::permissions;
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;
const FOLDERS: usize = 3;
const FILES_PER_FOLDER: usize = 2;
const ITEMS: usize = FOLDERS * (1 + FILES_PER_FOLDER);

#[derive(Debug, Clone)]
struct Case {
    global_admin: bool,
    /// 0 none, 1 viewer, 2 editor, 3 admin; per folder.
    roles: Vec<u8>,
    /// Soft-deleted flags: first FOLDERS entries are folders, then files.
    deleted: Vec<bool>,
    /// Stars by the actor / by another user, same indexing as `deleted`.
    mine: Vec<bool>,
    others: Vec<bool>,
}

fn case() -> impl Strategy<Value = Case> {
    (
        any::<bool>(),
        proptest::collection::vec(0u8..4, FOLDERS),
        proptest::collection::vec(any::<bool>(), ITEMS),
        proptest::collection::vec(any::<bool>(), ITEMS),
        proptest::collection::vec(any::<bool>(), ITEMS),
    )
        .prop_map(|(global_admin, roles, deleted, mine, others)| Case {
            global_admin,
            roles,
            deleted,
            mine,
            others,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/starred-view");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "starred-view-test-secret-0123456789abcdef"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Star', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<i64>()
        .await?
        .expect("user id");
    Ok(User::find(id).await?.expect("user"))
}

async fn insert_folder(name: &str, deleted: bool) -> laravel::Result<i64> {
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("folder id");
    if deleted {
        db::query!("UPDATE folders SET deleted_at = CURRENT_TIMESTAMP WHERE id = {id}")
            .update()
            .await?;
    }
    Ok(id)
}

async fn insert_file(name: &str, folder_id: i64, user_id: i64, deleted: bool) -> laravel::Result<i64> {
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
         VALUES ({name}, 'p', 'file', '10', {folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("file id");
    if deleted {
        db::query!("UPDATE files SET deleted_at = CURRENT_TIMESTAMP WHERE id = {id}")
            .update()
            .await?;
    }
    Ok(id)
}

async fn star(user_id: i64, kind: &str, id: i64) -> laravel::Result<()> {
    db::query!("INSERT INTO file_stars (user_id, starrable_type, starrable_id) VALUES ({user_id}, {kind}, {id})")
        .insert()
        .await?;
    Ok(())
}

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let tag = uuid::Uuid::new_v4();
    let owner = insert_user().await.map_err(e)?;
    let actor = insert_user().await.map_err(e)?;
    let other = insert_user().await.map_err(e)?;
    if c.global_admin {
        permissions::assign_role(actor.id, "admin").await.map_err(e)?;
    }

    // items[i] = (kind, id); folders first, then files grouped by folder.
    let mut items: Vec<(&'static str, i64)> = Vec::new();
    let mut folder_ids = Vec::new();
    for f in 0..FOLDERS {
        let id = insert_folder(&format!("f{f}-{tag}"), c.deleted[f]).await.map_err(e)?;
        let folder = Folder::find(id).await.map_err(e)?.expect("folder");
        folder.init_authored_folder().await.map_err(e)?;
        let role = match c.roles[f] {
            1 => Some("viewer"),
            2 => Some("editor"),
            3 => Some("admin"),
            _ => None,
        };
        if let Some(role) = role {
            permissions::assign_role(actor.id, &format!("Folder.{id}.{role}"))
                .await
                .map_err(e)?;
        }
        folder_ids.push(id);
        items.push(("folder", id));
    }
    for (f, folder_id) in folder_ids.iter().enumerate() {
        for k in 0..FILES_PER_FOLDER {
            let idx = FOLDERS + f * FILES_PER_FOLDER + k;
            let id = insert_file(&format!("file{idx}-{tag}"), *folder_id, owner.id, c.deleted[idx])
                .await
                .map_err(e)?;
            items.push(("file", id));
        }
    }

    for (i, (kind, id)) in items.iter().enumerate() {
        if c.mine[i] {
            star(actor.id, kind, *id).await.map_err(e)?;
        }
        if c.others[i] {
            star(other.id, kind, *id).await.map_err(e)?;
        }
    }

    // Independent model of expected result.
    let folder_accessible = |f: usize| !c.deleted[f] && (c.global_admin || c.roles[f] > 0);
    let mut expected = BTreeSet::new();
    for (i, (kind, id)) in items.iter().enumerate() {
        let accessible = if i < FOLDERS {
            folder_accessible(i)
        } else {
            !c.deleted[i] && folder_accessible((i - FOLDERS) / FILES_PER_FOLDER)
        };
        if c.mine[i] && accessible {
            expected.insert((kind.to_string(), *id));
        }
    }

    let response = app
        .post("/api/v1/starred")
        .acting_as(&actor)
        .json(serde_json::json!({}))
        .await;
    let status = response.status().as_u16();
    let body: serde_json::Value = response.json();
    if status != 200 {
        return Err(format!("status {status}: {body}"));
    }
    let list = body["data"]["items"]
        .as_array()
        .ok_or_else(|| format!("no items array: {body}"))?;
    let mut actual = BTreeSet::new();
    for item in list {
        let kind = item["item_type"].as_str().ok_or("missing item_type")?.to_string();
        let id = item["id"].as_i64().ok_or("missing id")?;
        if item["starred"] != serde_json::json!(true) {
            return Err(format!("item not flagged starred: {item}"));
        }
        if !actual.insert((kind, id)) {
            return Err(format!("duplicate item in view: {item}"));
        }
    }
    if actual != expected {
        return Err(format!("starred view {actual:?} != expected {expected:?}"));
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 22: Starred view shows only the user's own accessible stars
#[test]
fn starred_view_shows_only_own_accessible_stars() {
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
