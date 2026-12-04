//! Property test: dashboard totals equal the underlying sums (Req 13.5).
//!
//! Runs the real `POST /api/v1/admin/dashboard` handler against an in-process
//! SQLite database migrated with the application's migrations (Postgres is not
//! used). One database is shared by all cases and grows case by case; a model
//! of the expected counts and byte sum is kept alongside. Each case adds users,
//! folders, files (some trashed, some with an unparsable `size`) and file
//! versions, then the reported totals must equal the model. Counting rules
//! follow the service docs: trashed files and file versions are included, a
//! non-numeric `size` counts as 0 bytes.

use app::models::User;
use app::services::permissions;
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
enum SizeText {
    Bytes(u32),
    Invalid(&'static str),
}

impl SizeText {
    fn text(&self) -> String {
        match self {
            SizeText::Bytes(n) => n.to_string(),
            SizeText::Invalid(s) => (*s).to_string(),
        }
    }

    fn bytes(&self) -> i64 {
        match self {
            SizeText::Bytes(n) => i64::from(*n),
            SizeText::Invalid(_) => 0,
        }
    }
}

#[derive(Debug, Clone)]
struct FileSpec {
    size: SizeText,
    trashed: bool,
    versions: Vec<SizeText>,
}

#[derive(Debug, Clone)]
struct Case {
    extra_users: usize,
    extra_folders: usize,
    files: Vec<FileSpec>,
}

fn size_text() -> impl Strategy<Value = SizeText> {
    prop_oneof![
        8 => any::<u32>().prop_map(SizeText::Bytes),
        2 => (0u32..1000).prop_map(SizeText::Bytes),
        1 => prop_oneof![Just("abc"), Just(""), Just("-5"), Just("1.5")].prop_map(SizeText::Invalid),
    ]
}

fn case() -> impl Strategy<Value = Case> {
    let file =
        (size_text(), any::<bool>(), prop::collection::vec(size_text(), 0..3)).prop_map(|(size, trashed, versions)| {
            FileSpec {
                size,
                trashed,
                versions,
            }
        });
    (0usize..4, 0usize..4, prop::collection::vec(file, 0..6)).prop_map(|(extra_users, extra_folders, files)| Case {
        extra_users,
        extra_folders,
        files,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/dashboard-totals");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "dashboard-totals-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Dash', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<i64>()
        .await?
        .expect("user id");
    Ok(User::find(id).await?.expect("user"))
}

async fn insert_folder(name: &str) -> laravel::Result<i64> {
    db::query!(
        "INSERT INTO folders (name, created_at, updated_at) \
         VALUES ({name}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("folder id"))
}

async fn insert_file(name: &str, folder_id: i64, user_id: i64, spec: &FileSpec) -> laravel::Result<i64> {
    let size = spec.size.text();
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
         VALUES ({name}, 'p', 'file', {size}, {folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("file id");
    if spec.trashed {
        db::query!("UPDATE files SET deleted_at = CURRENT_TIMESTAMP WHERE id = {id}")
            .update()
            .await?;
    }
    for (i, version) in spec.versions.iter().enumerate() {
        let number = i as i64 + 1;
        let vsize = version.text();
        let hash = format!("h-{name}-{number}");
        let vpath = format!("v/{name}/{number}");
        db::query!(
            "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by) \
             VALUES ({id}, {number}, {vsize}, {hash}, {vpath}, {user_id})"
        )
        .insert()
        .await?;
    }
    Ok(id)
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Model {
    users: i64,
    files: i64,
    folders: i64,
    bytes: i64,
}

async fn check_case(app: &Application, admin: &User, model: &mut Model, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let tag = uuid::Uuid::new_v4();

    let mut users = Vec::new();
    for _ in 0..c.extra_users {
        users.push(insert_user().await.map_err(e)?);
        model.users += 1;
    }
    // Files need a folder and an owner: always create one folder.
    let folder = insert_folder(&format!("root-{tag}")).await.map_err(e)?;
    model.folders += 1;
    for n in 0..c.extra_folders {
        insert_folder(&format!("extra-{n}-{tag}")).await.map_err(e)?;
        model.folders += 1;
    }
    for (n, spec) in c.files.iter().enumerate() {
        let owner = if users.is_empty() {
            admin.id
        } else {
            users[n % users.len()].id
        };
        insert_file(&format!("f-{n}-{tag}"), folder, owner, spec)
            .await
            .map_err(e)?;
        model.files += 1;
        model.bytes += spec.size.bytes() + spec.versions.iter().map(SizeText::bytes).sum::<i64>();
    }

    let response = app
        .post("/api/v1/admin/dashboard")
        .acting_as(admin)
        .json(serde_json::json!({}))
        .await;
    let status = response.status().as_u16();
    let body: serde_json::Value = response.json();
    if status != 200 {
        return Err(format!("status {status}: {body}"));
    }
    let data = &body["data"];
    let got = Model {
        users: data["total_users"].as_i64().ok_or("total_users missing")?,
        files: data["total_files"].as_i64().ok_or("total_files missing")?,
        folders: data["total_folders"].as_i64().ok_or("total_folders missing")?,
        bytes: data["total_used_bytes"].as_i64().ok_or("total_used_bytes missing")?,
    };
    if got != *model {
        return Err(format!("dashboard {got:?} != expected {model:?}"));
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 49: Dashboard totals equal the underlying sums
#[test]
fn dashboard_totals_equal_the_underlying_sums() {
    let cases = cases();
    let app = application();
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let admin = insert_user().await.expect("admin");
            permissions::assign_role(admin.id, "admin").await.expect("assign admin");
            let mut model = Model {
                users: 1,
                ..Model::default()
            };
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(&handle, &admin, &mut model, c).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
