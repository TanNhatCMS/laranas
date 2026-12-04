//! Property test: invalid Share_Link tokens are rejected uniformly (Requirement 6.3).
//!
//! Runs the real `ShareLinkService` and the public handlers
//! (`POST /api/v1/share/access`, `POST /api/v1/share/content`) against an
//! in-process SQLite database migrated with the application's migrations, the
//! same approach as `quota_atomic_prop.rs`. Postgres is not used.
//!
//! Each case builds a real file or folder, then presents a token that is invalid
//! for one of three reasons: expired, revoked, or unknown (random). For every
//! reason the service must resolve to `None`, and both handlers must answer
//! 404 with a body identical to the body for any other reason: no metadata
//! (names, ids, role, expiry) and no echo of the token.

use app::services::share_links::{ShareLinkService, ShareableKind};
use laravel::db::{self, col, values};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone, Copy)]
enum Reason {
    Expired,
    Revoked,
    Unknown,
}

#[derive(Debug, Clone)]
struct Case {
    reason: Reason,
    folder_target: bool,
    role_editor: bool,
    block_download: bool,
    /// Seconds in the past for `Expired`.
    expired_ago: i64,
    /// Whether to also send a `folder_id` / `file_id` / mode in the request.
    mode_download: bool,
    /// Random token text for `Unknown` (any printable string, possibly empty).
    junk: String,
}

fn case() -> impl Strategy<Value = Case> {
    (
        prop_oneof![Just(Reason::Expired), Just(Reason::Revoked), Just(Reason::Unknown)],
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        1i64..10_000_000,
        any::<bool>(),
        prop_oneof![
            "[A-Za-z0-9_-]{0,64}",
            // Looks like a real token: 32 bytes url-safe base64 without padding.
            "[A-Za-z0-9_-]{43}",
        ],
    )
        .prop_map(
            |(reason, folder_target, role_editor, block_download, expired_ago, mode_download, junk)| Case {
                reason,
                folder_target,
                role_editor,
                block_download,
                expired_ago,
                mode_download,
                junk,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/share-link-invalid");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "share-link-invalid-test-secret-0123456789"),
        ])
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

async fn insert_folder(name: &str, parent: Option<u64>) -> laravel::Result<u64> {
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, {parent}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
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

/// Response status plus body, so uniformity covers both.
async fn post(app: &Application, uri: &str, body: serde_json::Value) -> (u16, serde_json::Value) {
    let response = app.post(uri).json(body).await;
    let status = response.status().as_u16();
    (status, response.json())
}

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let user_id = insert_user().await.map_err(e)?;
    let secret_name = format!("secret-{}", uuid::Uuid::new_v4());
    let root = insert_folder(&format!("{secret_name}-folder"), None).await.map_err(e)?;
    let file = insert_file(&format!("{secret_name}-file"), root, user_id)
        .await
        .map_err(e)?;
    let (kind, shareable_id) = if c.folder_target {
        (ShareableKind::Folder, root)
    } else {
        (ShareableKind::File, file)
    };
    let role = if c.role_editor { "editor" } else { "viewer" };

    let token = match c.reason {
        Reason::Unknown => c.junk.clone(),
        Reason::Expired | Reason::Revoked => {
            let now: Timestamp = laravel::now().into();
            let expires_at =
                (matches!(c.reason, Reason::Expired)).then(|| Timestamp::from_second(now.as_second() + 3600).unwrap());
            let created = ShareLinkService::create(user_id, kind, shareable_id, role, expires_at, c.block_download)
                .await
                .map_err(|err| format!("create: {err:?}"))?;
            match c.reason {
                Reason::Expired => {
                    let now: Timestamp = laravel::now().into();
                    let past = Timestamp::from_second(now.as_second() - c.expired_ago).unwrap();
                    db::table("share_links")
                        .filter(col("id").eq(created.link.id))
                        .update(values! { expires_at: past })
                        .await
                        .map_err(e)?;
                }
                _ => {
                    ShareLinkService::revoke(created.link.id).await.map_err(e)?;
                }
            }
            created.token
        }
    };

    // Service level: no result for any invalid reason.
    let resolved = ShareLinkService::resolve(&token).await.map_err(e)?;
    if resolved.is_some() {
        return Err(format!("{:?}: resolve returned a link for an invalid token", c.reason));
    }

    // Handler level: identical 404 for every reason, with no metadata.
    let mode = if c.mode_download { "download" } else { "preview" };
    let requests = [
        (
            "/api/v1/share/access",
            serde_json::json!({ "token": token, "folder_id": root }),
        ),
        ("/api/v1/share/access", serde_json::json!({ "token": token })),
        (
            "/api/v1/share/content",
            serde_json::json!({ "token": token, "file_id": file, "mode": mode }),
        ),
    ];
    for (uri, body) in requests {
        let (status, json) = post(app, uri, body).await;
        if status != 404 {
            return Err(format!("{:?} {uri}: status {status}, expected 404 ({json})", c.reason));
        }
        let text = json.to_string();
        for leak in [
            secret_name.as_str(),
            "viewer",
            "editor",
            "expires_at",
            "block_download",
            "token_hash",
        ] {
            if text.contains(leak) {
                return Err(format!("{:?} {uri}: body leaks `{leak}`: {text}", c.reason));
            }
        }
        // The reference result for a never-issued token on the same endpoint.
        let (ref_status, ref_json) = post(
            app,
            uri,
            serde_json::json!({ "token": "never-issued-reference-token", "file_id": file, "mode": mode }),
        )
        .await;
        // Short junk tokens (e.g. "l") can occur inside the fixed message itself; only
        // text absent from the reference body would be a real echo.
        if !token.is_empty() && text.contains(&token) && !ref_json.to_string().contains(&token) {
            return Err(format!("{:?} {uri}: body echoes the token: {text}", c.reason));
        }
        if (status, &json) != (ref_status, &ref_json) {
            return Err(format!(
                "{:?} {uri}: result differs from unknown-token result: {status} {json} vs {ref_status} {ref_json}",
                c.reason
            ));
        }
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 4: Invalid tokens are rejected uniformly
#[test]
fn invalid_tokens_are_rejected_uniformly() {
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

/// Example: an empty token and a missing `token` field give the same 404 too.
#[test]
fn empty_and_missing_token_give_the_same_not_found() {
    let app = application();
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let (s1, b1) = post(&handle, "/api/v1/share/access", serde_json::json!({ "token": "" })).await;
            let (s2, b2) = post(&handle, "/api/v1/share/access", serde_json::json!({})).await;
            let (s3, b3) = post(&handle, "/api/v1/share/access", serde_json::json!({ "token": "nope" })).await;
            assert_eq!((s1, &b1), (404, &b3));
            assert_eq!((s2, &b2), (404, &b3));
            assert_eq!(s3, 404);
        }));
}
