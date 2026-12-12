//! Property test: a Share_Link token grants exactly its role's access
//! (Requirement 6.2).
//!
//! Runs the real `ShareLinkService` against an in-process SQLite database
//! migrated with the application's migrations (`refresh_database`), the same
//! approach as `quota_atomic_prop.rs`. Postgres is not used.
//!
//! Each case creates a user plus a folder and a file, then several active
//! links (random target kind, role, expiry in the future, download-block) on
//! them. `ShareLinkService::resolve` is called with only the token (no
//! account involved) and must return the link it was issued for, with the
//! target kind and exactly the access derived from the role and the
//! download-block flag, independently expressed here:
//! - viewer: read only; editor: read + create + update; nobody: delete;
//! - download is allowed exactly when the link is not download-blocked.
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
struct LinkSpec {
    folder: bool,
    editor: bool,
    block_download: bool,
    /// Seconds in the future until expiry, `None` = never expires.
    expires_in: Option<i64>,
}

fn link_spec() -> impl Strategy<Value = LinkSpec> {
    (
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        proptest::option::of(60i64..10_000_000),
    )
        .prop_map(|(folder, editor, block_download, expires_in)| LinkSpec {
            folder,
            editor,
            block_download,
            expires_in,
        })
}

fn cases() -> Vec<Vec<LinkSpec>> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = proptest::collection::vec(link_spec(), 1..6);
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/share-link-access");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::configure()
        .replace_env(Env::from_iter([
            ("APP_ENV", "testing"),
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "share-link-access-test-secret-0123456789abc"),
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

/// Creates a folder and a file inside it; returns `(folder_id, file_id)`.
async fn insert_targets(user_id: u64) -> laravel::Result<(u64, u64)> {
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
    let file_id = db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("file id");
    Ok((folder_id, file_id))
}

async fn check_case(specs: &[LinkSpec]) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let user_id = insert_user().await.map_err(e)?;
    let (folder_id, file_id) = insert_targets(user_id).await.map_err(e)?;
    let now: Timestamp = laravel::now().into();

    let mut issued = Vec::new();
    for spec in specs {
        let (kind, target) = if spec.folder {
            (ShareableKind::Folder, folder_id)
        } else {
            (ShareableKind::File, file_id)
        };
        let role = if spec.editor { "editor" } else { "viewer" };
        let expires = spec
            .expires_in
            .map(|s| Timestamp::from_second(now.as_second() + s).unwrap());
        let created = ShareLinkService::create(user_id, kind, target, role, expires, spec.block_download)
            .await
            .map_err(|err| format!("create {spec:?}: {err:?}"))?;
        issued.push((spec, kind, target, created));
    }

    for (spec, kind, target, created) in &issued {
        // Only the token is presented: no user id, no session.
        let resolved = ShareLinkService::resolve(&created.token)
            .await
            .map_err(e)?
            .ok_or_else(|| format!("{spec:?}: valid token did not resolve"))?;
        if resolved.link.id != created.link.id || resolved.kind != *kind || resolved.link.shareable_id != *target {
            return Err(format!(
                "{spec:?}: token resolved to a different link/target: {:?}",
                resolved.link
            ));
        }
        let access = resolved.access;
        let want_write = spec.editor;
        let ok = access.read
            && access.create == want_write
            && access.update == want_write
            && !access.delete
            && access.download == !spec.block_download;
        if !ok {
            return Err(format!("{spec:?}: access {access:?} is not exactly the role's access"));
        }
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 3: Share_Link token grants exactly its role's access
#[test]
fn share_link_token_grants_exactly_its_roles_access() {
    let cases = cases();
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            for (n, specs) in cases.iter().enumerate() {
                if let Err(message) = check_case(specs).await {
                    panic!("case {n} failed: {message}\nspecs: {specs:#?}");
                }
            }
        }));
}
