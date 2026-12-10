//! Property test: Share_Link tokens are never stored in plaintext (Req 6.9).
//!
//! Runs the real `ShareLinkService` against an in-process SQLite database
//! migrated with the application's migrations (same approach as
//! `share_link_creation_prop.rs`; Postgres is not used). For any generated
//! link, the plain token appears nowhere in the stored `share_links` row (only
//! its SHA-256 hex hash) and nowhere in the `list_active` output, while the
//! token still resolves through its hash.

use app::services::share_links::{ShareLinkService, ShareableKind, hash_token};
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/share-link-hashing");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::configure()
        .replace_env(Env::from_iter([
            ("APP_ENV", "testing"),
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "share-link-hashing-test-secret-0123456789"),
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
    let token = created.token.clone();
    let id = created.link.id;
    let expected_hash = hash_token(&token);

    // Stored hash is the 64-char SHA-256 hex of the token, not the token.
    if expected_hash.len() != 64 || !expected_hash.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err("hash_token is not 64 hex characters".into());
    }
    if expected_hash == token {
        return Err("hash equals the plain token".into());
    }

    // Raw stored row: every column concatenated; the token must not appear.
    let raw_row = db::query!(
        "SELECT COALESCE(CAST(id AS TEXT), '') || '|' || COALESCE(token_hash, '') || '|' || \
         COALESCE(shareable_type, '') || '|' || COALESCE(CAST(shareable_id AS TEXT), '') || '|' || \
         COALESCE(role, '') || '|' || COALESCE(CAST(expires_at AS TEXT), '') || '|' || \
         COALESCE(CAST(block_download AS TEXT), '') || '|' || COALESCE(CAST(created_by AS TEXT), '') || '|' || \
         COALESCE(CAST(revoked_at AS TEXT), '') || '|' || COALESCE(CAST(created_at AS TEXT), '') || '|' || \
         COALESCE(CAST(updated_at AS TEXT), '') FROM share_links WHERE id = {id}"
    )
    .scalar::<String>()
    .await
    .map_err(e)?
    .ok_or("share_links row not found")?;
    if raw_row.contains(&token) {
        return Err(format!("plain token found in stored row: {raw_row}"));
    }
    let stored_hash = db::query!("SELECT token_hash FROM share_links WHERE id = {id}")
        .scalar::<String>()
        .await
        .map_err(e)?
        .ok_or("token_hash missing")?;
    if stored_hash != expected_hash {
        return Err("stored token_hash is not SHA-256 hex of the token".into());
    }

    // Subsequent reads (find, list) never expose the plain token.
    let found = ShareLinkService::find(id).await.map_err(e)?.ok_or("link not found")?;
    if format!("{found:?}").contains(&token) {
        return Err("plain token found in find() output".into());
    }
    let listed = ShareLinkService::list_active(kind, target).await.map_err(e)?;
    if !listed.iter().any(|l| l.id == id) {
        return Err("created link missing from list_active".into());
    }
    if format!("{listed:?}").contains(&token) {
        return Err("plain token found in list output".into());
    }
    for l in &listed {
        if l.token_hash == token {
            return Err("listed token_hash equals plain token".into());
        }
    }

    // The token still resolves through its hash.
    let resolved = ShareLinkService::resolve(&token).await.map_err(e)?;
    if resolved.map(|r| r.link.id) != Some(id) {
        return Err("token does not resolve to the created link".into());
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 10: Share_Link tokens are never stored in plaintext
#[test]
fn share_link_tokens_are_never_stored_in_plaintext() {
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
