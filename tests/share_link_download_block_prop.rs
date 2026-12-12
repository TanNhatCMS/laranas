//! Property test: download-blocked Share_Links still allow preview (Requirement 6.4).
//!
//! Part 1 checks the pure rule `share_links::access_for` for every role and flag.
//! Part 2 creates real links with `ShareLinkService::create` against an in-process
//! SQLite database (migrated with `refresh_database`, same approach as
//! `quota_atomic_prop.rs`; Postgres is not used), resolves the raw token with
//! `ShareLinkService::resolve`, and applies the same decision the
//! `/share/content` handler makes: preview needs `access.read`, download needs
//! `access.download`.

use app::services::share_links::{CreateError, ShareLinkService, ShareableKind, access_for};
use laravel::config::Env;
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

/// Same decision as `http::handlers::share_links::content`.
fn preview_allowed(access: &app::services::share_links::ShareAccess) -> bool {
    access.read
}
fn download_allowed(access: &app::services::share_links::ShareAccess) -> bool {
    access.read && access.download
}

fn role() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("viewer"), Just("editor")]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: CASES, failure_persistence: None, ..ProptestConfig::default() })]

    // Feature: laranas-drive-parity, Property 5: Download-blocked links still allow preview
    #[test]
    fn blocked_links_allow_preview_and_reject_download(role in role()) {
        let access = access_for(role, true).expect("known role");
        prop_assert!(preview_allowed(&access));
        prop_assert!(!download_allowed(&access));
        prop_assert!(!access.download);
    }

    // Feature: laranas-drive-parity, Property 5: Download-blocked links still allow preview
    #[test]
    fn unblocked_links_allow_both(role in role()) {
        let access = access_for(role, false).expect("known role");
        prop_assert!(preview_allowed(&access));
        prop_assert!(download_allowed(&access));
    }
}

#[derive(Debug, Clone)]
struct Case {
    role: &'static str,
    folder: bool,
    /// Seconds in the future, or no expiry.
    expires_in: Option<i64>,
}

fn cases() -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy =
        (role(), any::<bool>(), proptest::option::of(3_600i64..10_000_000)).prop_map(|(role, folder, expires_in)| {
            Case {
                role,
                folder,
                expires_in,
            }
        });
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/share-link-download-block");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::configure()
        .replace_env(Env::from_iter([
            ("APP_ENV", "testing"),
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "share-link-test-secret-0123456789abcdef"),
            ("APP_URL", "http://localhost"),
            ("URL_SIGNER_KEY", "test-url-signer-key-0123456789abcdefghij"),
        ]))
        .refresh_database()
        .create()
}

async fn seed() -> laravel::Result<(u64, u64, u64)> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Share', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let user_id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id");
    let folder_name = format!("root-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({folder_name}, NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let folder_id = db::query!("SELECT id FROM folders WHERE name = {folder_name}")
        .scalar::<u64>()
        .await?
        .expect("folder id");
    let file_name = format!("f-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
         VALUES ({file_name}, 'p', 'file', '1', {folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let file_id = db::query!("SELECT id FROM files WHERE name = {file_name}")
        .scalar::<u64>()
        .await?
        .expect("file id");
    Ok((user_id, folder_id, file_id))
}

async fn check(case: &Case, user_id: u64, folder_id: u64, file_id: u64) -> Result<(), String> {
    let (kind, id) = if case.folder {
        (ShareableKind::Folder, folder_id)
    } else {
        (ShareableKind::File, file_id)
    };
    let now: laravel::time::Timestamp = laravel::now().into();
    let expires_at = case
        .expires_in
        .map(|secs| laravel::time::Timestamp::from_second(now.as_second() + secs).unwrap());

    let blocked = ShareLinkService::create(user_id, kind, id, case.role, expires_at, true)
        .await
        .map_err(|e: CreateError| format!("create blocked: {e:?}"))?;
    let open = ShareLinkService::create(user_id, kind, id, case.role, expires_at, false)
        .await
        .map_err(|e: CreateError| format!("create open: {e:?}"))?;

    let b = ShareLinkService::resolve(&blocked.token)
        .await
        .map_err(|e| format!("{e:?}"))?
        .ok_or("blocked link did not resolve")?;
    if !b.link.block_download {
        return Err("block_download flag not stored".into());
    }
    if !preview_allowed(&b.access) {
        return Err("preview rejected for blocked link".into());
    }
    if download_allowed(&b.access) || b.access.download {
        return Err("download allowed for blocked link".into());
    }

    let o = ShareLinkService::resolve(&open.token)
        .await
        .map_err(|e| format!("{e:?}"))?
        .ok_or("open link did not resolve")?;
    if !(preview_allowed(&o.access) && download_allowed(&o.access)) {
        return Err("unblocked link should allow preview and download".into());
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 5: Download-blocked links still allow preview
#[test]
fn stored_download_blocked_links_resolve_with_preview_but_no_download() {
    let cases = cases();
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let (user_id, folder_id, file_id) = seed().await.expect("seed");
            for (n, case) in cases.iter().enumerate() {
                if let Err(message) = check(case, user_id, folder_id, file_id).await {
                    panic!("case {n} failed: {message}\ncase: {case:?}");
                }
            }
        }));
}
