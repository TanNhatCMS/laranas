//! Property test: starring is idempotent (Req 9.1).
//!
//! Drives the authenticated handler `POST /api/v1/stars/set` against an
//! in-process SQLite database migrated with the application's migrations (same
//! approach as `share_link_manage_auth_prop.rs`). Postgres is not used.
//!
//! Each case picks a file or folder and a sequence of star/unstar operations,
//! each repeated several times. After the first application of an operation the
//! `file_stars` rows for that user and item must not change on any repeat, the
//! row count must be 1 (starred) or 0 (unstarred), and another user's star on
//! the same item must stay untouched.

use app::models::User;
use app::services::permissions;
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct Case {
    folder_target: bool,
    /// Each entry: (starred, number of times the request is repeated, 1..=4).
    ops: Vec<(bool, u8)>,
}

fn case() -> impl Strategy<Value = Case> {
    (any::<bool>(), prop::collection::vec((any::<bool>(), 1u8..=4), 1..=6))
        .prop_map(|(folder_target, ops)| Case { folder_target, ops })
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/star-idempotence");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "star-idempotence-test-secret-0123456789"),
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

async fn star_count(user_id: u64, kind: &str, id: u64) -> Result<i64, String> {
    db::query!(
        "SELECT COUNT(*) FROM file_stars WHERE user_id = {user_id} AND starrable_type = {kind} AND starrable_id = {id}"
    )
    .scalar::<i64>()
    .await
    .map_err(|e| format!("{e:?}"))?
    .ok_or_else(|| "no count".to_string())
}

async fn total_stars(user_id: u64) -> Result<i64, String> {
    db::query!("SELECT COUNT(*) FROM file_stars WHERE user_id = {user_id}")
        .scalar::<i64>()
        .await
        .map_err(|e| format!("{e:?}"))?
        .ok_or_else(|| "no count".to_string())
}

async fn set_star(app: &Application, actor: &User, kind: &str, id: u64, starred: bool) -> Result<(), String> {
    let response = app
        .post("/api/v1/stars/set")
        .acting_as(actor)
        .json(serde_json::json!({ "starrable_type": kind, "starrable_id": id, "starred": starred }))
        .await;
    let status = response.status().as_u16();
    let json: serde_json::Value = response.json();
    if status != 200 {
        return Err(format!("stars/set starred={starred} returned {status}: {json}"));
    }
    if json["data"]["starred"] != serde_json::json!(starred) {
        return Err(format!("response starred mismatch: {json}"));
    }
    Ok(())
}

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let tag = uuid::Uuid::new_v4();
    // A global admin can read every folder, so the read check never masks the property.
    let user = insert_user().await.map_err(e)?;
    permissions::assign_role(user.id, "admin").await.map_err(e)?;
    let other = insert_user().await.map_err(e)?;
    permissions::assign_role(other.id, "admin").await.map_err(e)?;

    let folder = insert_folder(&format!("star-{tag}")).await.map_err(e)?;
    let (kind, id) = if c.folder_target {
        ("folder", folder)
    } else {
        (
            "file",
            insert_file(&format!("file-{tag}"), folder, user.id).await.map_err(e)?,
        )
    };

    // Another user's star on the same item must never change.
    set_star(app, &other, kind, id, true).await?;

    let mut expected = 0i64;
    for (n, (starred, repeats)) in c.ops.iter().enumerate() {
        set_star(app, &user, kind, id, *starred).await?;
        expected = i64::from(*starred);
        let after_first = star_count(user.id, kind, id).await?;
        let total_first = total_stars(user.id).await?;
        if after_first != expected || total_first != expected {
            return Err(format!(
                "op {n} starred={starred}: count {after_first} (total {total_first}), expected {expected}"
            ));
        }
        for r in 1..*repeats {
            set_star(app, &user, kind, id, *starred).await?;
            let count = star_count(user.id, kind, id).await?;
            let total = total_stars(user.id).await?;
            if count != after_first || total != total_first {
                return Err(format!(
                    "op {n} repeat {r} starred={starred}: count {count} (total {total}) differs from {after_first} ({total_first})"
                ));
            }
        }
        if star_count(other.id, kind, id).await? != 1 {
            return Err(format!("op {n}: other user's star changed"));
        }
    }
    let _ = expected;
    Ok(())
}

// Feature: laranas-drive-parity, Property 21: Starring is idempotent
#[test]
fn starring_is_idempotent() {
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
