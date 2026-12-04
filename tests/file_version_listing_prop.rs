//! Property test: version listing is strictly descending by version number
//! (Requirement 7.5).
//!
//! Runs the real `FileVersionService::list` and the handler
//! `POST /api/v1/file/versions` against an in-process SQLite database migrated
//! with the application's migrations (same approach as
//! `share_link_invalid_prop.rs`). Postgres is not used.
//!
//! Each case inserts a random set of distinct version numbers for one file, in
//! random insertion order, plus unrelated versions on another file. Listing must
//! return exactly the file's own version numbers, strictly descending.

use app::models::User;
use app::services::file_versions::FileVersionService;
use app::services::permissions;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use std::collections::HashSet;

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct Case {
    /// Distinct version numbers of the target file, in insertion order.
    numbers: Vec<i64>,
    /// Distinct version numbers of another file (must never be listed).
    other: Vec<i64>,
}

fn numbers(max_len: usize) -> impl Strategy<Value = Vec<i64>> {
    prop::collection::hash_set(1i64..2000, 0..=max_len)
        .prop_map(|s| s.into_iter().collect::<Vec<_>>())
        .prop_shuffle()
}

fn case() -> impl Strategy<Value = Case> {
    (numbers(30), numbers(8)).prop_map(|(numbers, other)| Case { numbers, other })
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/file-version-listing");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "file-version-listing-test-secret-0123456789"),
        ])
        .create()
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

async fn insert_versions(file_id: u64, user_id: u64, numbers: &[i64]) -> laravel::Result<()> {
    for number in numbers {
        let path = format!("versions/{file_id}/{number}");
        db::query!(
            "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by) \
             VALUES ({file_id}, {number}, '1', 'h', {path}, {user_id})"
        )
        .insert()
        .await?;
    }
    Ok(())
}

async fn check_case(app: &Application, admin: &User, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let tag = uuid::Uuid::new_v4();
    let folder = insert_folder(&format!("f-{tag}")).await.map_err(e)?;
    let file = insert_file(&format!("a-{tag}"), folder, admin.id).await.map_err(e)?;
    let other_file = insert_file(&format!("b-{tag}"), folder, admin.id).await.map_err(e)?;
    insert_versions(file, admin.id, &c.numbers).await.map_err(e)?;
    insert_versions(other_file, admin.id, &c.other).await.map_err(e)?;

    let mut expected = c.numbers.clone();
    expected.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(expected.iter().collect::<HashSet<_>>().len(), expected.len());

    // Service level.
    let listed = FileVersionService::list(file).await.map_err(e)?;
    let got: Vec<i64> = listed.iter().map(|v| v.version_number).collect();
    if got != expected {
        return Err(format!("service: got {got:?}, expected {expected:?}"));
    }
    if got.windows(2).any(|w| w[0] <= w[1]) {
        return Err(format!("service: not strictly descending: {got:?}"));
    }
    if listed.iter().any(|v| v.file_id != file) {
        return Err("service: listed a version of another file".into());
    }

    // Handler level.
    let response = app
        .post("/api/v1/file/versions")
        .acting_as(admin)
        .json(serde_json::json!({ "id": file }))
        .await;
    let status = response.status().as_u16();
    let body: serde_json::Value = response.json();
    if status != 200 {
        return Err(format!("handler: status {status}: {body}"));
    }
    let handler: Vec<i64> = body["data"]["versions"]
        .as_array()
        .ok_or_else(|| format!("handler: no versions array: {body}"))?
        .iter()
        .map(|v| v["version_number"].as_i64().unwrap_or(-1))
        .collect();
    if handler != expected {
        return Err(format!("handler: got {handler:?}, expected {expected:?}"));
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 14: Version listing is strictly descending by version number
#[test]
fn version_listing_is_strictly_descending() {
    let cases = cases();
    let app = application();
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let admin = create!(User {
                name: "Admin",
                username: "admin",
                password: "password",
            })
            .await
            .expect("admin");
            permissions::assign_role(admin.id, "admin").await.expect("role");
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(&handle, &admin, c).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
