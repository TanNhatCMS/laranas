//! Property test: the item activity feed is ordered and access-filtered (Req 12.4).
//!
//! Runs the authenticated handler `POST /api/v1/activity` against an in-process
//! SQLite database migrated with the application's migrations (same approach as
//! `file_version_access_prop.rs`). Postgres is not used.
//!
//! Each case builds a folder (real `Folder.{id}.*` roles) with a file, writes
//! activity rows with arbitrary (often tied) timestamps for the target item and
//! for unrelated subjects (another file, a folder sharing the file's id string,
//! the other kind of subject), then requests the feed as an actor:
//! - actors with read access (global admin, folder admin/editor/viewer) get 200
//!   with exactly the target's entries, ordered by (`created_at`, `id`)
//!   descending, also when walked page by page;
//! - actors without read access get 403 and no entries;
//! - a nonexistent item gives 404 to non-admins.

use app::models::User;
use app::services::access_grants;
use app::services::permissions;
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;
const BASE: i64 = 1_700_000_000;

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
    /// Feed of a file (true) or of a folder (false).
    file_subject: bool,
    item_exists: bool,
    /// Second offsets of the target's entries (duplicates produce ties).
    target_offsets: Vec<i64>,
    /// Offsets of entries on other subjects (must never appear).
    noise_offsets: Vec<i64>,
    per_page: i64,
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
        prop_oneof![9 => Just(true), 1 => Just(false)],
        prop::collection::vec(0i64..6, 0..9),
        prop::collection::vec(0i64..6, 0..6),
        1i64..5,
    )
        .prop_map(
            |(actor, file_subject, item_exists, target_offsets, noise_offsets, per_page)| Case {
                actor,
                file_subject,
                item_exists,
                target_offsets,
                noise_offsets,
                per_page,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/activity-feed");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "activity-feed-test-secret-0123456789abcdef"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Feed', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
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

/// Inserts an activity row with an explicit timestamp; returns its id.
async fn insert_activity(model: &str, subject_id: u64, causer: u64, offset: i64) -> laravel::Result<u64> {
    let at = laravel::time::Timestamp::from_second(BASE + offset).expect("timestamp");
    let subject = subject_id.to_string();
    let causer = causer.to_string();
    let tag = uuid::Uuid::new_v4().to_string();
    db::query!(
        "INSERT INTO activity_log (log_name, description, subject_type, subject_id, causer_type, causer_id, created_at, updated_at) \
         VALUES ('drive', {tag}, {model}, {subject}, 'App\\Models\\User', {causer}, {at}, {at})"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM activity_log WHERE description = {tag}")
        .scalar::<u64>()
        .await?
        .expect("activity id"))
}

async fn post(app: &Application, actor: &User, body: serde_json::Value) -> (u16, serde_json::Value) {
    let response = app.post("/api/v1/activity").acting_as(actor).json(body).await;
    let status = response.status().as_u16();
    (status, response.json())
}

fn ids_of(json: &serde_json::Value) -> Vec<u64> {
    json["data"]["activities"]
        .as_array()
        .map(|a| a.iter().map(|e| e["id"].as_u64().expect("entry id")).collect())
        .unwrap_or_default()
}

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let tag = uuid::Uuid::new_v4();
    let owner = insert_user().await.map_err(e)?;
    let actor = insert_user().await.map_err(e)?;
    let folder = insert_folder(&format!("folder-{tag}")).await.map_err(e)?;
    let unrelated = insert_folder(&format!("other-{tag}")).await.map_err(e)?;
    let file = insert_file(&format!("file-{tag}"), folder, owner.id).await.map_err(e)?;
    let other_file = insert_file(&format!("file2-{tag}"), folder, owner.id)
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
        Actor::OtherFolderAdmin => access_grants::add(
            access_grants::Object::Folder(unrelated),
            actor.id,
            access_grants::Relation::Admin,
        )
        .await
        .map_err(e)?,
    }

    let (kind, model, real_id) = if c.file_subject {
        ("file", "App\\Models\\File", file)
    } else {
        ("folder", "App\\Models\\Folder", folder)
    };
    let (other_model, other_kind_id) = if c.file_subject {
        ("App\\Models\\Folder", file) // other kind, same id value
    } else {
        ("App\\Models\\File", folder)
    };
    let subject_id = if c.item_exists { real_id } else { real_id + 1_000_000 };

    // Entries are inserted in a scrambled order so id order differs from time order.
    let mut expected: Vec<(i64, u64)> = Vec::new(); // (offset, id)
    for off in &c.target_offsets {
        let id = insert_activity(model, subject_id, owner.id, *off).await.map_err(e)?;
        expected.push((*off, id));
    }
    for off in &c.noise_offsets {
        insert_activity(
            model,
            if c.file_subject { other_file } else { unrelated },
            owner.id,
            *off,
        )
        .await
        .map_err(e)?;
        insert_activity(other_model, other_kind_id, owner.id, *off)
            .await
            .map_err(e)?;
    }
    expected.sort_by(|a, b| b.cmp(a));
    let expected_ids: Vec<u64> = expected.iter().map(|(_, id)| *id).collect();

    let can_read = !matches!(c.actor, Actor::Nobody | Actor::OtherFolderAdmin);
    let body = |page: i64, per_page: i64| serde_json::json!({ "subject_type": kind, "subject_id": subject_id, "page": page, "per_page": per_page });
    let (status, json) = post(app, &actor, body(1, 200)).await;

    if !c.item_exists && c.actor != Actor::GlobalAdmin {
        if status != 404 {
            return Err(format!(
                "{:?} missing item: status {status}, expected 404 ({json})",
                c.actor
            ));
        }
        return Ok(());
    }

    if !(can_read || c.actor == Actor::GlobalAdmin) {
        if status != 403 {
            return Err(format!("{:?}: status {status}, expected 403 ({json})", c.actor));
        }
        if !ids_of(&json).is_empty() || json.to_string().contains("causer") {
            return Err(format!("403 body leaks activity entries: {json}"));
        }
        return Ok(());
    }

    if status != 200 {
        return Err(format!("{:?}: status {status}, expected 200 ({json})", c.actor));
    }
    let got = ids_of(&json);
    if got != expected_ids {
        return Err(format!("full feed {got:?} != expected {expected_ids:?}"));
    }
    let times: Vec<i64> = json["data"]["activities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            a["created_at"]
                .as_str()
                .and_then(|s| s.parse::<laravel::time::Timestamp>().ok())
                .map(|t| t.as_second())
                .unwrap_or(i64::MIN)
        })
        .collect();
    if times.windows(2).any(|w| w[0] < w[1]) {
        return Err(format!("created_at not descending: {times:?}"));
    }

    // Walking pages yields the same sequence.
    let mut walked = Vec::new();
    let mut page = 1;
    loop {
        let (status, json) = post(app, &actor, body(page, c.per_page)).await;
        if status != 200 {
            return Err(format!("page {page}: status {status} ({json})"));
        }
        walked.extend(ids_of(&json));
        if !json["data"]["has_more"].as_bool().unwrap_or(false) {
            break;
        }
        page += 1;
        if page > 20 {
            return Err("pagination did not terminate".into());
        }
    }
    if walked != expected_ids {
        return Err(format!("paged feed {walked:?} != expected {expected_ids:?}"));
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 43: Activity feed is ordered and access-filtered
#[test]
fn activity_feed_is_ordered_and_access_filtered() {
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
