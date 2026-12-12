//! Property test: Share_Link creation stores valid, well-formed grants (Req 6.1).
//!
//! Runs the real `ShareLinkService::create` against an in-process SQLite
//! database migrated with the application's migrations (same approach as
//! `quota_atomic_prop.rs`; Postgres is not used). Inputs are generated up front
//! with a proptest `TestRunner` (100 cases) and checked in an async loop.
//!
//! For any target kind, role in {viewer, editor}, optional future expiry and
//! download-block flag, the returned token decodes to at least 32 bytes, the
//! stored record has the requested role/flags/target/creator, only the SHA-256
//! hash of the token is stored, and the stored row matches the returned link.

use app::services::share_links::{ShareLinkService, ShareableKind, hash_token};
use base64::Engine;
use laravel::config::Env;
use laravel::db;
use laravel::time::Timestamp;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct Case {
    folder_target: bool,
    role_editor: bool,
    block_download: bool,
    /// Seconds in the future, or no expiry.
    expires_in: Option<i64>,
}

fn case() -> impl Strategy<Value = Case> {
    (
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        proptest::option::of(60i64..100_000_000),
    )
        .prop_map(|(folder_target, role_editor, block_download, expires_in)| Case {
            folder_target,
            role_editor,
            block_download,
            expires_in,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/share-link-creation");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::configure()
        .replace_env(Env::from_iter([
            ("APP_ENV", "testing"),
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "share-link-creation-test-secret-0123456789"),
            ("APP_URL", "http://localhost"),
            ("URL_SIGNER_KEY", "test-url-signer-key-0123456789abcdefghij"),
        ]))
        .refresh_database()
        .create()
}

async fn insert_user() -> laravel::Result<u64> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Share', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id"))
}

async fn insert_folder(name: &str) -> laravel::Result<u64> {
    db::query!(
        "INSERT INTO folders (name, created_at, updated_at) \
         VALUES ({name}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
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

async fn check_case(c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let user_id = insert_user().await.map_err(e)?;
    let tag = uuid::Uuid::new_v4();
    let folder = insert_folder(&format!("folder-{tag}")).await.map_err(e)?;
    let file = insert_file(&format!("file-{tag}"), folder, user_id).await.map_err(e)?;
    let (kind, target) = if c.folder_target {
        (ShareableKind::Folder, folder)
    } else {
        (ShareableKind::File, file)
    };
    let role = if c.role_editor { "editor" } else { "viewer" };
    let now: Timestamp = laravel::now().into();
    let expires_at = c
        .expires_in
        .map(|secs| Timestamp::from_second(now.as_second() + secs).unwrap());

    let created = ShareLinkService::create(user_id, kind, target, role, expires_at, c.block_download)
        .await
        .map_err(|err| format!("create failed: {err:?}"))?;

    // Token: URL-safe base64 of at least 32 bytes.
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(&created.token)
        .map_err(|err| format!("token is not url-safe base64: {err}"))?;
    if raw.len() < 32 {
        return Err(format!("token has only {} bytes", raw.len()));
    }

    let link = &created.link;
    // Only the hash is stored, never the plain token.
    if link.token_hash != hash_token(&created.token) || link.token_hash == created.token {
        return Err("stored token_hash is not the SHA-256 hex of the token".into());
    }
    if link.role != role {
        return Err(format!("role {} != requested {role}", link.role));
    }
    if link.block_download != c.block_download {
        return Err("block_download not passed through".into());
    }
    if link.expires_at.map(|t| t.as_second()) != expires_at.map(|t| t.as_second()) {
        return Err(format!(
            "expires_at {:?} != requested {:?}",
            link.expires_at, expires_at
        ));
    }
    if link.shareable_type != kind.as_str() || link.shareable_id != target || link.created_by != user_id {
        return Err("target or creator not stored unchanged".into());
    }
    if link.revoked_at.is_some() {
        return Err("new link is already revoked".into());
    }

    // The persisted row equals the returned record.
    let stored = ShareLinkService::find(link.id)
        .await
        .map_err(e)?
        .ok_or("created link not found in database")?;
    if stored.token_hash != link.token_hash
        || stored.role != role
        || stored.block_download != c.block_download
        || stored.shareable_type != kind.as_str()
        || stored.shareable_id != target
        || stored.expires_at.map(|t| t.as_second()) != expires_at.map(|t| t.as_second())
    {
        return Err("stored row differs from the requested grant".into());
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 2: Share_Link creation stores valid, well-formed grants
#[test]
fn share_link_creation_stores_valid_well_formed_grants() {
    let cases = cases();
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(c).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
