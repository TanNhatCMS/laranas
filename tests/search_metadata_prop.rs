//! Property test: metadata search returns only items matching every filter (Req 13.1).
//!
//! Runs the real `POST /api/v1/file/search` handler (`auth::search_file`, which
//! applies `services::search::SearchFilters`) against an in-process SQLite
//! database migrated with the application's migrations, the same approach as
//! `share_link_manage_auth_prop.rs`. Postgres is not used.
//!
//! Each case seeds files (random type, owner, updated day) and folders (random
//! updated day) under a unique name tag, then searches that tag as a global
//! admin with a random combination of `type`, `date_from`/`date_to` and owner
//! (`owner_id` or `owner` username) filters. The returned ids must equal the
//! set computed by an independent oracle: every item matches every given
//! filter, and no matching item is missing.

use std::collections::BTreeSet;

use app::models::User;
use app::services::permissions;
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;
const KINDS: [&str; 7] = ["link", "document", "image", "video", "audio", "file", "folder"];

#[derive(Debug, Clone)]
struct FileSpec {
    kind: usize,  // index into KINDS[..6]
    owner: usize, // 0 or 1
    day: u32,     // 1..=10
}

#[derive(Debug, Clone)]
struct Case {
    files: Vec<FileSpec>,
    folder_days: Vec<u32>,
    types: Option<Vec<usize>>, // indexes into KINDS
    type_as_string: bool,
    date_from: Option<u32>,
    date_to: Option<u32>,
    owner: Option<(usize, bool)>, // (owner index, by username)
}

fn case() -> impl Strategy<Value = Case> {
    (
        prop::collection::vec((0usize..6, 0usize..2, 1u32..=10), 0..8),
        prop::collection::vec(1u32..=10, 0..4),
        prop::option::of(prop::collection::vec(0usize..7, 1..4)),
        any::<bool>(),
        prop::option::of(1u32..=10),
        prop::option::of(1u32..=10),
        prop::option::of((0usize..2, any::<bool>())),
    )
        .prop_map(
            |(files, folder_days, types, type_as_string, date_from, date_to, owner)| Case {
                files: files
                    .into_iter()
                    .map(|(kind, owner, day)| FileSpec { kind, owner, day })
                    .collect(),
                folder_days,
                types,
                type_as_string,
                date_from,
                date_to,
                owner,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/search-metadata");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "search-metadata-test-secret-0123456789abcdef"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Search', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<i64>()
        .await?
        .expect("user id");
    Ok(User::find(id).await?.expect("user"))
}

fn stamp(day: u32) -> String {
    format!("2024-01-{day:02} 12:00:00")
}

async fn insert_folder(name: &str, day: u32) -> laravel::Result<i64> {
    let at = stamp(day);
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, NULL, {at}, {at})"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("folder id"))
}

async fn insert_file(name: &str, kind: &str, folder_id: i64, user_id: i64, day: u32) -> laravel::Result<i64> {
    let at = stamp(day);
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
         VALUES ({name}, 'p', {kind}, '10', {folder_id}, {user_id}, {at}, {at})"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("file id"))
}

fn ids(json: &serde_json::Value, key: &str) -> BTreeSet<i64> {
    json["data"][key]
        .as_array()
        .map(|a| a.iter().map(|v| v["id"].as_i64().expect("id")).collect())
        .unwrap_or_default()
}

async fn check_case(app: &Application, admin: &User, owners: &[User; 2], c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let tag = uuid::Uuid::new_v4().to_string();

    let holder = insert_folder(&format!("holder-{tag}"), 1).await.map_err(e)?;

    let wanted_types: Option<BTreeSet<&str>> = c.types.as_ref().map(|t| t.iter().map(|i| KINDS[*i]).collect());
    let in_range = |day: u32| c.date_from.is_none_or(|f| day >= f) && c.date_to.is_none_or(|t| day <= t);
    let type_ok = |kind: &str| wanted_types.as_ref().is_none_or(|w| w.contains(kind));

    let mut expected_files = BTreeSet::new();
    for (i, f) in c.files.iter().enumerate() {
        let kind = KINDS[f.kind];
        let id = insert_file(&format!("f{i}-{tag}"), kind, holder, owners[f.owner].id, f.day)
            .await
            .map_err(e)?;
        if type_ok(kind) && in_range(f.day) && c.owner.is_none_or(|(o, _)| o == f.owner) {
            expected_files.insert(id);
        }
    }
    let mut expected_folders = BTreeSet::new();
    for (i, day) in c.folder_days.iter().enumerate() {
        let id = insert_folder(&format!("d{i}-{tag}"), *day).await.map_err(e)?;
        // Folders have no owner: an owner filter excludes them.
        if type_ok("folder") && in_range(*day) && c.owner.is_none() {
            expected_folders.insert(id);
        }
    }
    // The holder folder (day 1) also contains the tag in its name.
    if type_ok("folder") && in_range(1) && c.owner.is_none() {
        expected_folders.insert(holder);
    }

    let mut body = serde_json::json!({ "name": tag });
    if let Some(types) = &c.types {
        let names: Vec<&str> = types.iter().map(|i| KINDS[*i]).collect();
        body["type"] = if c.type_as_string && names.len() == 1 {
            serde_json::json!(names[0])
        } else {
            serde_json::json!(names)
        };
    }
    if let Some(d) = c.date_from {
        body["date_from"] = serde_json::json!(format!("2024-01-{d:02}"));
    }
    if let Some(d) = c.date_to {
        body["date_to"] = serde_json::json!(format!("2024-01-{d:02}"));
    }
    if let Some((o, by_name)) = c.owner {
        if by_name {
            body["owner"] = serde_json::json!(owners[o].username);
        } else {
            body["owner_id"] = serde_json::json!(owners[o].id);
        }
    }

    let response = app
        .post("/api/v1/file/search")
        .acting_as(admin)
        .json(body.clone())
        .await;
    let status = response.status().as_u16();
    let json: serde_json::Value = response.json();
    if status != 200 {
        return Err(format!("status {status}: {json}\nbody: {body}"));
    }
    let (files, folders) = (ids(&json, "files"), ids(&json, "folders"));
    if files != expected_files {
        return Err(format!("files {files:?} != expected {expected_files:?}\nbody: {body}"));
    }
    if folders != expected_folders {
        return Err(format!(
            "folders {folders:?} != expected {expected_folders:?}\nbody: {body}"
        ));
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 46: Metadata search returns only items matching every given filter
#[test]
fn metadata_search_returns_only_items_matching_every_filter() {
    let cases = cases();
    let app = application();
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let admin = insert_user().await.expect("admin");
            permissions::assign_role(admin.id, "admin").await.expect("assign admin");
            let owners = [
                insert_user().await.expect("owner a"),
                insert_user().await.expect("owner b"),
            ];
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(&handle, &admin, &owners, c).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
