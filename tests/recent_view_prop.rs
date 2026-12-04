//! Property test: the Recent view is ordered and capped correctly (Req 9.3, 9.10).
//!
//! Calls the real `POST /api/v1/recent` handler against an in-process SQLite
//! database migrated with the application's migrations (Postgres is not used),
//! the same approach as `share_link_manage_auth_prop.rs`.
//!
//! Each case creates folders the actor can read (via a `Folder.{id}.admin`
//! role, or a global admin), folders the actor cannot access, soft-deleted
//! folders and files, and files with `updated_at` values drawn from a small
//! range so ties occur. The expected set is computed independently from the
//! generated data (for a global admin: every live item created so far, since
//! all cases share one database). Every page must hold at most 50 items; the pages together
//! must contain exactly the accessible items, ordered by `updated_at`
//! descending.

use std::collections::HashMap;

use app::models::User;
use app::services::permissions;
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;
const PAGE_SIZE: usize = 50;

#[derive(Debug, Clone)]
struct FolderSpec {
    /// Actor has a readable role on this folder.
    readable: bool,
    deleted: bool,
    /// Seconds after the base time.
    updated: u8,
    /// `(updated seconds, deleted)` for each file.
    files: Vec<(u8, bool)>,
}

#[derive(Debug, Clone)]
struct Case {
    global_admin: bool,
    folders: Vec<FolderSpec>,
}

fn folder_spec() -> impl Strategy<Value = FolderSpec> {
    (
        any::<bool>(),
        prop::bool::weighted(0.15),
        0u8..30,
        prop_oneof![
            3 => prop::collection::vec((0u8..30, prop::bool::weighted(0.15)), 0..8),
            1 => prop::collection::vec((0u8..30, prop::bool::weighted(0.15)), 40..90),
        ],
    )
        .prop_map(|(readable, deleted, updated, files)| FolderSpec {
            readable,
            deleted,
            updated,
            files,
        })
}

fn case() -> impl Strategy<Value = Case> {
    (prop::bool::weighted(0.25), prop::collection::vec(folder_spec(), 1..5))
        .prop_map(|(global_admin, folders)| Case { global_admin, folders })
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/recent-view");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "recent-view-test-secret-0123456789abcdef"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Recent', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<i64>()
        .await?
        .expect("user id");
    Ok(User::find(id).await?.expect("user"))
}

async fn insert_folder(name: &str, updated: u8, deleted: bool) -> laravel::Result<i64> {
    let offset = format!("+{updated} seconds");
    let deleted_at: Option<String> = deleted.then(|| "2024-01-01 00:00:00".to_string());
    db::query!(
        "INSERT INTO folders (name, folder_id, deleted_at, created_at, updated_at) \
         VALUES ({name}, NULL, {deleted_at}, CURRENT_TIMESTAMP, datetime('2024-02-01 00:00:00', {offset}))"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("folder id"))
}

async fn insert_file(name: &str, folder_id: i64, user_id: i64, updated: u8, deleted: bool) -> laravel::Result<i64> {
    let offset = format!("+{updated} seconds");
    let deleted_at: Option<String> = deleted.then(|| "2024-01-01 00:00:00".to_string());
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, deleted_at, created_at, updated_at) \
         VALUES ({name}, 'p', 'file', '10', {folder_id}, {user_id}, {deleted_at}, CURRENT_TIMESTAMP, \
         datetime('2024-02-01 00:00:00', {offset}))"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("file id"))
}

async fn check_case(app: &Application, c: &Case, world: &mut HashMap<(&'static str, i64), u8>) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let tag = uuid::Uuid::new_v4();
    let owner = insert_user().await.map_err(e)?;
    let actor = insert_user().await.map_err(e)?;

    // (item_type, id) -> updated seconds, for the items the actor may see.
    let mut expected: HashMap<(&'static str, i64), u8> = HashMap::new();

    if c.global_admin {
        permissions::assign_role(actor.id, "admin").await.map_err(e)?;
    }

    for (i, f) in c.folders.iter().enumerate() {
        let folder = insert_folder(&format!("folder-{i}-{tag}"), f.updated, f.deleted)
            .await
            .map_err(e)?;
        if f.readable {
            let role = format!("Folder.{folder}.admin");
            permissions::assign_role(actor.id, &role).await.map_err(e)?;
            let role_id = permissions::ensure_role(&role).await.map_err(e)?;
            let perm_id = permissions::ensure_permission(&format!("Folder.{folder}.read"))
                .await
                .map_err(e)?;
            permissions::give_permission_to_role(role_id, perm_id)
                .await
                .map_err(e)?;
        }
        // A global admin sees every live folder in the shared database,
        // including those created by earlier cases (kept in `world`).
        if !f.deleted {
            world.insert(("folder", folder), f.updated);
        }
        let visible_folder = !f.deleted && (c.global_admin || f.readable);
        if visible_folder {
            expected.insert(("folder", folder), f.updated);
        }
        for (j, (updated, deleted)) in f.files.iter().enumerate() {
            let file = insert_file(&format!("file-{i}-{j}-{tag}"), folder, owner.id, *updated, *deleted)
                .await
                .map_err(e)?;
            if !f.deleted && !deleted {
                world.insert(("file", file), *updated);
            }
            if visible_folder && !deleted {
                expected.insert(("file", file), *updated);
            }
        }
    }

    if c.global_admin {
        expected = world.clone();
    }

    let pages = expected.len().div_ceil(PAGE_SIZE).max(1);
    let mut seen: Vec<((String, i64), u8)> = Vec::new();
    for page in 1..=pages + 1 {
        let response = app
            .post(&format!("/api/v1/recent?page={page}"))
            .acting_as(&actor)
            .json(serde_json::json!({}))
            .await;
        let status = response.status().as_u16();
        let body: serde_json::Value = response.json();
        if status != 200 {
            return Err(format!("page {page}: status {status}: {body}"));
        }
        let paginator = &body["data"]["items"];
        let paginator = if paginator.is_null() { &body["items"] } else { paginator };
        let items = paginator["data"]
            .as_array()
            .ok_or_else(|| format!("page {page}: no items array in {body}"))?;
        if items.len() > PAGE_SIZE {
            return Err(format!(
                "page {page} holds {} items, more than {PAGE_SIZE}",
                items.len()
            ));
        }
        // Every page before the last is full; pages past the end are empty.
        let expected_len = expected.len().saturating_sub((page - 1) * PAGE_SIZE).min(PAGE_SIZE);
        if items.len() != expected_len {
            return Err(format!(
                "page {page} holds {} items, expected {expected_len}: {body}",
                items.len()
            ));
        }
        for item in items {
            let kind = item["item_type"].as_str().ok_or("item without item_type")?.to_string();
            let id = item["id"].as_i64().ok_or("item without id")?;
            let key: (&'static str, i64) = (if kind == "file" { "file" } else { "folder" }, id);
            let updated = *expected.get(&key).ok_or_else(|| {
                format!("page {page} returned inaccessible or deleted item {kind}#{id}: {item}; tag {tag}")
            })?;
            seen.push(((kind, id), updated));
        }
    }

    if seen.len() != expected.len() {
        return Err(format!("returned {} items, expected {}", seen.len(), expected.len()));
    }
    let mut unique: Vec<_> = seen.iter().map(|(k, _)| k.clone()).collect();
    unique.sort();
    unique.dedup();
    if unique.len() != seen.len() {
        return Err("an item appears on more than one page".into());
    }
    if seen.windows(2).any(|w| w[0].1 < w[1].1) {
        return Err(format!(
            "not ordered by updated_at descending: {:?}",
            seen.iter().map(|(_, u)| *u).collect::<Vec<_>>()
        ));
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 23: Recent view is ordered and capped correctly
#[test]
fn recent_view_is_ordered_and_capped_correctly() {
    let cases = cases();
    let app = application();
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let mut world = HashMap::new();
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(&handle, c, &mut world).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
