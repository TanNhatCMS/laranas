//! Property test: shared drive files survive member removal (Req 14.2).
//!
//! Runs the real `POST /api/v1/admin/shared-drives/remove-member` and
//! `POST /api/v1/admin/delete-user` handlers (which call
//! `SharedDriveService::detach_user`) against an in-process SQLite database
//! migrated with the application's migrations. Postgres is not used.
//!
//! Each case creates a drive, a sub folder, and 1-4 members that each own 1-3
//! files in the drive tree. A random sequence of removals (remove-member route,
//! user deletion, or both) is applied; afterwards every file that existed
//! before must still exist, not be trashed, and no longer belong to a deleted
//! user.

use app::models::User;
use app::services::permissions;
use app::services::shared_drives::SharedDriveService;
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Removal {
    None,
    RouteOnly,
    DeleteOnly,
    RouteThenDelete,
}

#[derive(Debug, Clone)]
struct Member {
    role: &'static str,
    /// For each file: true = in the sub folder, false = in the drive root.
    files_in_sub: Vec<bool>,
    removal: Removal,
}

#[derive(Debug, Clone)]
struct Case {
    members: Vec<Member>,
}

fn member() -> impl Strategy<Value = Member> {
    (
        prop_oneof![Just("admin"), Just("editor"), Just("viewer")],
        proptest::collection::vec(any::<bool>(), 1..=3),
        prop_oneof![
            Just(Removal::None),
            Just(Removal::RouteOnly),
            Just(Removal::DeleteOnly),
            Just(Removal::RouteThenDelete),
        ],
    )
        .prop_map(|(role, files_in_sub, removal)| Member {
            role,
            files_in_sub,
            removal,
        })
}

fn case() -> impl Strategy<Value = Case> {
    proptest::collection::vec(member(), 1..=4).prop_map(|members| Case { members })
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/shared-drive-member-removal");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "shared-drive-member-removal-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Drive', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<i64>()
        .await?
        .expect("user id");
    Ok(User::find(id).await?.expect("user"))
}

async fn insert_folder(name: &str, parent: Option<i64>) -> laravel::Result<i64> {
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, {parent}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("folder id"))
}

async fn insert_file(name: &str, folder_id: i64, user_id: i64) -> laravel::Result<i64> {
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
         VALUES ({name}, 'p', 'file', '10', {folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("file id"))
}

async fn post(app: &Application, uri: &str, actor: &User, body: serde_json::Value) -> (u16, serde_json::Value) {
    let response = app.post(uri).acting_as(actor).json(body).await;
    let status = response.status().as_u16();
    (status, response.json())
}

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let tag = uuid::Uuid::new_v4();

    // Drive roots hang under folder id 1 (Home); without it the first drive's
    // root would take id 1 and every later drive would nest inside it.
    let home = db::query!("SELECT COUNT(*) FROM folders WHERE id = 1")
        .scalar::<i64>()
        .await
        .map_err(e)?
        .unwrap_or(0);
    if home == 0 {
        db::query!(
            "INSERT INTO folders (id, name, created_at, updated_at) \
             VALUES (1, 'Home', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
        )
        .insert()
        .await
        .map_err(e)?;
    }

    let admin = insert_user().await.map_err(e)?;
    permissions::assign_role(admin.id, "admin").await.map_err(e)?;
    let drive = SharedDriveService::create(&format!("drive-{tag}"), &admin)
        .await
        .map_err(|err| format!("create drive: {err:?}"))?;
    let sub = insert_folder(&format!("sub-{tag}"), Some(drive.root_folder_id))
        .await
        .map_err(e)?;

    // (file id, owner user id, owner deleted?)
    let mut files: Vec<(i64, i64, bool)> = Vec::new();
    let mut users: Vec<(User, Removal)> = Vec::new();
    for (mi, m) in c.members.iter().enumerate() {
        let user = insert_user().await.map_err(e)?;
        SharedDriveService::add_member(drive.id, user.id, m.role)
            .await
            .map_err(|err| format!("add member: {err:?}"))?;
        for (fi, in_sub) in m.files_in_sub.iter().enumerate() {
            let folder = if *in_sub { sub } else { drive.root_folder_id };
            let id = insert_file(&format!("f-{tag}-{mi}-{fi}"), folder, user.id)
                .await
                .map_err(e)?;
            files.push((
                id,
                user.id,
                matches!(m.removal, Removal::DeleteOnly | Removal::RouteThenDelete),
            ));
        }
        users.push((user, m.removal));
    }

    for (user, removal) in &users {
        if matches!(removal, Removal::RouteOnly | Removal::RouteThenDelete) {
            let (status, json) = post(
                app,
                "/api/v1/admin/shared-drives/remove-member",
                &admin,
                serde_json::json!({ "drive_id": drive.id, "user_id": user.id }),
            )
            .await;
            if status != 200 {
                return Err(format!("remove-member status {status}: {json}"));
            }
        }
        if matches!(removal, Removal::DeleteOnly | Removal::RouteThenDelete) {
            let (status, json) = post(
                app,
                "/api/v1/admin/delete-user",
                &admin,
                serde_json::json!({ "id": user.id }),
            )
            .await;
            if status != 200 {
                return Err(format!("delete-user status {status}: {json}"));
            }
        }
    }

    for (id, owner, owner_deleted) in &files {
        let row = db::query!("SELECT user_id, deleted_at IS NULL AS alive FROM files WHERE id = {id}")
            .select_one()
            .await
            .map_err(e)?;
        let Some(row) = row else {
            return Err(format!("file {id} (owner {owner}) vanished"));
        };
        let alive: bool = row
            .try_get::<i64>("alive")
            .map(|v| v != 0)
            .or_else(|_| row.try_get("alive"))
            .map_err(e)?;
        if !alive {
            return Err(format!("file {id} was trashed"));
        }
        let current: i64 = row.try_get("user_id").map_err(e)?;
        if *owner_deleted {
            if current != admin.id {
                return Err(format!(
                    "file {id} of deleted user {owner} owned by {current}, expected custodian {}",
                    admin.id
                ));
            }
        } else if current != *owner {
            return Err(format!("file {id} owner changed {owner} -> {current}"));
        }
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 52: Shared drive files survive member removal
#[test]
fn shared_drive_files_survive_member_removal() {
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
