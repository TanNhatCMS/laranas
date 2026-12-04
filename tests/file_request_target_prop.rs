//! Property test: a file-request link accepts uploads only into its target
//! folder, without an account (Requirement 14.4).
//!
//! Runs the real handler `POST /api/v1/file-requests/upload` (unauthenticated,
//! multipart `token` + `files[]`) against an in-process SQLite database
//! migrated with the application's migrations and a faked `local` storage
//! disk. Postgres is not used.
//!
//! Each case creates several root folders, plus a child of the target folder,
//! and a file request for one of the roots. Then a batch of PDFs is uploaded
//! through the link without credentials. Expect:
//! - the response is 200 (no account needed);
//! - every file lands in the target folder (names may repeat, so the handler
//!   renames; the count of alive files equals the number uploaded);
//! - no other folder (other roots, the target's child) gains a file.

use app::models::{Folder, User};
use app::services::file_requests::FileRequestService;
use app::services::permissions;
use app::services::quota::QuotaService;
use laravel::db;
use laravel::http::client::Attachment;
use laravel::storage;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct Case {
    folder_count: usize,
    target: usize,
    names: Vec<String>,
    expires: bool,
}

fn case() -> impl Strategy<Value = Case> {
    (
        2usize..5,
        0usize..5,
        prop::collection::vec(prop_oneof![Just("a"), Just("b"), Just("c")], 1..5),
        any::<bool>(),
    )
        .prop_map(|(folder_count, target, names, expires)| Case {
            folder_count,
            target: target % folder_count,
            names: names.into_iter().map(|n| format!("{n}.pdf")).collect(),
            expires,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/file-request-target");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "file-request-target-test-secret-0123456789abcdef"),
        ])
        .create()
}

async fn insert_admin() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Owner', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<i64>()
        .await?
        .expect("user id");
    permissions::assign_role(id, "admin").await?;
    QuotaService::set_quota(id, 1_000_000_000).await?;
    Ok(User::find(id).await?.expect("user"))
}

async fn insert_folder(name: &str, parent: Option<i64>) -> laravel::Result<i64> {
    match parent {
        Some(p) => {
            db::query!(
                "INSERT INTO folders (name, folder_id, created_at, updated_at) \
                 VALUES ({name}, {p}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
            )
            .insert()
            .await?;
        }
        None => {
            db::query!(
                "INSERT INTO folders (name, created_at, updated_at) \
                 VALUES ({name}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
            )
            .insert()
            .await?;
        }
    }
    let id = db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("folder id");
    Folder::find_alive(id)
        .await?
        .expect("folder")
        .init_authored_folder()
        .await?;
    Ok(id)
}

async fn alive_files_in(folder: i64) -> Result<i64, String> {
    db::query!("SELECT COUNT(*) FROM files WHERE folder_id = {folder} AND deleted_at IS NULL")
        .scalar::<i64>()
        .await
        .map_err(|e| format!("{e:?}"))
        .map(|n| n.unwrap_or(0))
}

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let owner = insert_admin().await.map_err(e)?;
    let tag = uuid::Uuid::new_v4();
    let mut roots = Vec::new();
    for i in 0..c.folder_count {
        roots.push(insert_folder(&format!("root-{i}-{tag}"), None).await.map_err(e)?);
    }
    let target = roots[c.target];
    let child = insert_folder(&format!("child-{tag}"), Some(target)).await.map_err(e)?;
    let mut others: Vec<i64> = roots.iter().copied().filter(|id| *id != target).collect();
    others.push(child);

    let created = FileRequestService::create(owner.id, target, None)
        .await
        .map_err(|err| format!("create: {err:?}"))?;

    let mut request = app
        .post("/api/v1/file-requests/upload")
        .form([("token", created.token.as_str())]);
    for name in &c.names {
        request = request.attach(
            "files[]",
            Attachment::from_data(format!("%PDF-1.4 {name}").into_bytes(), name.as_str()),
        );
    }
    let response = request.await;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(format!("upload status {status} ({})", response.json()));
    }

    let in_target = alive_files_in(target).await?;
    if in_target != c.names.len() as i64 {
        return Err(format!("target has {in_target} files, expected {}", c.names.len()));
    }
    for other in others {
        let n = alive_files_in(other).await?;
        if n != 0 {
            return Err(format!("folder {other} (not the target) has {n} files"));
        }
    }
    let owner_id = owner.id;
    let owned = db::query!("SELECT COUNT(*) FROM files WHERE folder_id = {target} AND user_id = {owner_id}")
        .scalar::<i64>()
        .await
        .map_err(|err| format!("{err:?}"))?
        .unwrap_or(0);
    if owned != c.names.len() as i64 {
        return Err(format!(
            "{owned} target files owned by link creator, expected {}",
            c.names.len()
        ));
    }
    let _ = c.expires;
    Ok(())
}

// Feature: laranas-drive-parity, Property 54: File-request links accept uploads only into their target folder
#[test]
fn file_request_links_accept_uploads_only_into_their_target_folder() {
    let cases = cases();
    let app = application();
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let _disk = storage::fake("local").expect("fake local disk");
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(&handle, c).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
