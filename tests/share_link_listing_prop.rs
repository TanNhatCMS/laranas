//! Property test: Share_Link listing exposes exactly the defined fields (Requirement 6.6).
//!
//! Runs the real `POST /api/v1/share-links/list` handler against an in-process
//! SQLite database migrated with the application's migrations (same approach as
//! `share_link_invalid_prop.rs`). Postgres is not used.
//!
//! Each case creates one item with 1..=4 Share_Links of random role, expiry and
//! download flag, then lists them as an admin. Every listed entry must carry
//! id, role, expires_at, block_download, created_by and created_at with the
//! stored values, only fields from the defined set, and never a token or hash
//! (neither as a key nor anywhere in the response text).

use app::models::User;
use app::services::permissions;
use app::services::share_links::{ShareLinkService, ShareableKind};
use laravel::db::{self};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use serde_json::Value;

const CASES: u32 = 100;

/// Fields Requirement 6.6 requires.
const REQUIRED: [&str; 6] = ["id", "role", "expires_at", "block_download", "created_by", "created_at"];
/// Extra non-sensitive descriptive fields the handler adds (target and creator name).
const EXTRA_ALLOWED: [&str; 3] = ["shareable_type", "shareable_id", "created_by_name"];

#[derive(Debug, Clone)]
struct LinkSpec {
    editor: bool,
    block_download: bool,
    /// Seconds in the future, or no expiry.
    expires_in: Option<i64>,
}

#[derive(Debug, Clone)]
struct Case {
    folder_target: bool,
    links: Vec<LinkSpec>,
}

fn case() -> impl Strategy<Value = Case> {
    let link = (any::<bool>(), any::<bool>(), proptest::option::of(3_600i64..10_000_000)).prop_map(
        |(editor, block_download, expires_in)| LinkSpec {
            editor,
            block_download,
            expires_in,
        },
    );
    (any::<bool>(), proptest::collection::vec(link, 1..=4))
        .prop_map(|(folder_target, links)| Case { folder_target, links })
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/share-link-listing");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "share-link-listing-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_admin() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Lister', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id");
    permissions::assign_role(id, "admin").await?;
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

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let admin = insert_admin().await.map_err(e)?;
    let tag = uuid::Uuid::new_v4();
    let root = insert_folder(&format!("root-{tag}")).await.map_err(e)?;
    let file = insert_file(&format!("file-{tag}"), root, admin.id).await.map_err(e)?;
    let (kind, shareable_id) = if c.folder_target {
        (ShareableKind::Folder, root)
    } else {
        (ShareableKind::File, file)
    };

    // (id, role, block_download, has_expiry, token, hash)
    let mut created = Vec::new();
    for spec in &c.links {
        let now: Timestamp = laravel::now().into();
        let expires_at = spec
            .expires_in
            .map(|s| Timestamp::from_second(now.as_second() + s).unwrap());
        let role = if spec.editor { "editor" } else { "viewer" };
        let made = ShareLinkService::create(admin.id, kind, shareable_id, role, expires_at, spec.block_download)
            .await
            .map_err(|err| format!("create: {err:?}"))?;
        created.push((
            made.link.id,
            role,
            spec.block_download,
            spec.expires_in.is_some(),
            made.token,
            made.link.token_hash.clone(),
        ));
    }

    let response = app
        .post("/api/v1/share-links/list")
        .acting_as(&admin)
        .json(serde_json::json!({ "shareable_type": kind.as_str(), "shareable_id": shareable_id }))
        .await;
    let status = response.status().as_u16();
    let json: Value = response.json();
    if status != 200 {
        return Err(format!("list status {status}: {json}"));
    }
    let text = json.to_string();
    let items = json
        .pointer("/share_links")
        .or_else(|| json.pointer("/data/share_links"))
        .and_then(Value::as_array)
        .ok_or_else(|| format!("no share_links array: {text}"))?;

    if items.len() != created.len() {
        return Err(format!(
            "expected {} entries, got {}: {text}",
            created.len(),
            items.len()
        ));
    }
    for (id, role, block, has_expiry, token, hash) in &created {
        let item = items
            .iter()
            .find(|item| item.get("id").and_then(Value::as_u64) == Some(*id))
            .ok_or_else(|| format!("link {id} missing from listing: {text}"))?;
        let object = item.as_object().ok_or_else(|| format!("entry not an object: {item}"))?;
        for key in REQUIRED {
            if !object.contains_key(key) {
                return Err(format!("link {id}: missing field `{key}`: {item}"));
            }
        }
        for key in object.keys() {
            if !REQUIRED.contains(&key.as_str()) && !EXTRA_ALLOWED.contains(&key.as_str()) {
                return Err(format!("link {id}: unexpected field `{key}`: {item}"));
            }
            if key.contains("token") || key.contains("hash") || key.contains("secret") {
                return Err(format!("link {id}: sensitive field `{key}`: {item}"));
            }
        }
        if object["role"] != serde_json::json!(role) {
            return Err(format!("link {id}: role mismatch: {item}"));
        }
        if object["block_download"] != serde_json::json!(block) {
            return Err(format!("link {id}: block_download mismatch: {item}"));
        }
        if object["created_by"].as_u64() != Some(admin.id) {
            return Err(format!("link {id}: created_by mismatch: {item}"));
        }
        if object["expires_at"].is_null() == *has_expiry {
            return Err(format!("link {id}: expires_at presence mismatch: {item}"));
        }
        if object["created_at"].is_null() {
            return Err(format!("link {id}: created_at is null: {item}"));
        }
        if text.contains(token.as_str()) || text.contains(hash.as_str()) {
            return Err(format!("link {id}: response contains token or hash: {text}"));
        }
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 7: Share_Link listing exposes exactly the defined fields
#[test]
fn listing_exposes_exactly_the_defined_fields() {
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
