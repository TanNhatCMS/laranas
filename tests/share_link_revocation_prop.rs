//! Property test: revoking a Share_Link is a one-way transition (Requirement 6.5).
//!
//! Runs the real `ShareLinkService` against an in-process SQLite database
//! migrated with the application's migrations (`refresh_database`), the same
//! approach as `quota_atomic_prop.rs`. Postgres is not used.
//!
//! Each case creates a user, a folder and a file, then one "target" link and
//! one "bystander" link on the same file with random role, expiry and
//! download-block. It resolves the target a random number of times, revokes it
//! (possibly repeatedly, interleaved with more resolves) and checks:
//! - before revocation the token resolves;
//! - after revocation every resolve returns `None`, however many succeeded
//!   before, and `list_active` no longer contains the link;
//! - repeated revocation is idempotent and keeps the first `revoked_at`;
//! - the bystander link still resolves.
//!
//! Inputs are generated up front with a proptest `TestRunner` and checked in
//! an async loop (shrinking is not applied; a failure prints the case).

use app::services::share_links::{ShareLinkService, ShareableKind};
use laravel::config::Env;
use laravel::db;
use laravel::time::Timestamp;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct Case {
    editor: bool,
    block_download: bool,
    /// Seconds in the future until expiry, `None` = never expires.
    expires_in: Option<i64>,
    resolves_before: usize,
    /// Number of revoke calls (>= 1); resolves are checked after each one.
    revokes: usize,
    resolves_after: usize,
}

fn case() -> impl Strategy<Value = Case> {
    (
        any::<bool>(),
        any::<bool>(),
        proptest::option::of(60i64..10_000_000),
        0usize..8,
        1usize..4,
        1usize..8,
    )
        .prop_map(
            |(editor, block_download, expires_in, resolves_before, revokes, resolves_after)| Case {
                editor,
                block_download,
                expires_in,
                resolves_before,
                revokes,
                resolves_after,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/share-link-revocation");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::configure()
        .replace_env(Env::from_iter([
            ("APP_ENV", "testing"),
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "share-link-revocation-test-secret-0123456789"),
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

async fn insert_file(user_id: u64) -> laravel::Result<u64> {
    let folder = format!("folder-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({folder}, NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let folder_id = db::query!("SELECT id FROM folders WHERE name = {folder}")
        .scalar::<u64>()
        .await?
        .expect("folder id");
    let name = format!("file-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
         VALUES ({name}, 'p', 'file', '1', {folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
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
    let file_id = insert_file(user_id).await.map_err(e)?;
    let role = if c.editor { "editor" } else { "viewer" };
    let now: Timestamp = laravel::now().into();
    let expires = c
        .expires_in
        .map(|s| Timestamp::from_second(now.as_second() + s).unwrap());

    let target = ShareLinkService::create(user_id, ShareableKind::File, file_id, role, expires, c.block_download)
        .await
        .map_err(|err| format!("create target: {err:?}"))?;
    let bystander = ShareLinkService::create(user_id, ShareableKind::File, file_id, "viewer", None, false)
        .await
        .map_err(|err| format!("create bystander: {err:?}"))?;

    for i in 0..c.resolves_before {
        let r = ShareLinkService::resolve(&target.token).await.map_err(e)?;
        if r.is_none() {
            return Err(format!("resolve {i} before revocation returned None"));
        }
    }

    let mut first_revoked_at: Option<Timestamp> = None;
    for n in 0..c.revokes {
        if !ShareLinkService::revoke(target.link.id).await.map_err(e)? {
            return Err(format!("revoke {n} returned false for an existing link"));
        }
        let stored = ShareLinkService::find(target.link.id)
            .await
            .map_err(e)?
            .ok_or("link row vanished after revoke")?;
        let revoked_at = stored.revoked_at.ok_or(format!("revoke {n}: revoked_at not set"))?;
        match first_revoked_at {
            None => first_revoked_at = Some(revoked_at),
            Some(first) if first != revoked_at => {
                return Err(format!("revoke {n} changed revoked_at {first:?} -> {revoked_at:?}"));
            }
            Some(_) => {}
        }
        for i in 0..c.resolves_after {
            if ShareLinkService::resolve(&target.token).await.map_err(e)?.is_some() {
                return Err(format!("resolve {i} after revoke {n} still succeeded"));
            }
        }
        let active = ShareLinkService::list_active(ShareableKind::File, file_id)
            .await
            .map_err(e)?;
        if active.iter().any(|l| l.id == target.link.id) {
            return Err(format!("revoked link still listed active after revoke {n}"));
        }
        if !active.iter().any(|l| l.id == bystander.link.id) {
            return Err("bystander link missing from active list".into());
        }
    }

    if ShareLinkService::resolve(&bystander.token).await.map_err(e)?.is_none() {
        return Err("bystander link stopped resolving".into());
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 6: Revocation is a one-way transition
#[test]
fn revocation_is_a_one_way_transition() {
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

/// Example: revoking an unknown id reports `false` and changes nothing.
#[test]
fn revoking_unknown_link_returns_false() {
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            assert!(!ShareLinkService::revoke(987_654_321).await.unwrap());
        }));
}
