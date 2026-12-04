//! Property test: a shared drive's root folder is owned by the drive (Req 14.1).
//!
//! Creates drives through `POST /api/v1/admin/shared-drives/create` against an
//! in-process SQLite database migrated with the application's migrations, the
//! same approach as `share_link_manage_auth_prop.rs`. Postgres is not used.
//!
//! "Ownership resolves to the drive" is checked through the quota/ownership
//! resolution the application uses: `QuotaService::drive_for_folder` and
//! `QuotaService::account_for` must return the drive (never the creating admin
//! or another member) for the root folder and every folder below it, while a
//! folder outside any drive still resolves to the uploading user.

use app::models::User;
use app::services::permissions;
use app::services::quota::{QuotaAccount, QuotaService};
use app::services::shared_drives::SharedDriveService;
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct Case {
    name: String,
    /// Depth of the chain of sub folders created below the drive root.
    depth: usize,
    /// Extra members added to the drive after creation.
    extra_members: usize,
    /// Use a second admin as creator (not the first admin in the database).
    second_admin: bool,
}

fn case() -> impl Strategy<Value = Case> {
    ("[A-Za-z0-9 _-]{1,40}", 0usize..4, 0usize..3, any::<bool>()).prop_map(
        |(name, depth, extra_members, second_admin)| Case {
            name,
            depth,
            extra_members,
            second_admin,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/shared-drive-ownership");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "shared-drive-ownership-test-secret-0123456789"),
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

async fn insert_home() -> laravel::Result<()> {
    db::query!(
        "INSERT INTO folders (id, name, folder_id, created_at, updated_at) \
         VALUES (1, 'Home', NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(())
}

async fn check_case(app: &Application, admins: &[User], c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let tag = uuid::Uuid::new_v4();
    let admin = &admins[usize::from(c.second_admin)];
    let name = format!("{}-{tag}", c.name.trim());

    let response = app
        .post("/api/v1/admin/shared-drives/create")
        .acting_as(admin)
        .json(serde_json::json!({ "name": name }))
        .await;
    let status = response.status().as_u16();
    let body: serde_json::Value = response.json();
    if status != 200 {
        return Err(format!("create returned {status}: {body}"));
    }

    let drive = SharedDriveService::list()
        .await
        .map_err(e)?
        .into_iter()
        .find(|d| d.name == name)
        .ok_or("created drive not listed")?;
    if !body
        .to_string()
        .contains(&format!("\"root_folder_id\":{}", drive.root_folder_id))
    {
        return Err(format!("response does not report the root folder: {body}"));
    }
    if drive.root_folder_id == 1 {
        return Err("drive root is the Home folder".into());
    }

    // The root folder is a distinct folder, directly under Home.
    let parent = db::query!("SELECT folder_id FROM folders WHERE id = {drive.root_folder_id}")
        .scalar::<Option<i64>>()
        .await
        .map_err(e)?
        .flatten();
    if parent != Some(1) {
        return Err(format!("root folder parent is {parent:?}, expected Some(1)"));
    }

    // Members (and the creator) do not change who owns the root.
    for _ in 0..c.extra_members {
        let member = insert_user().await.map_err(e)?;
        SharedDriveService::add_member(drive.id, member.id, "editor")
            .await
            .map_err(|err| format!("add_member: {err:?}"))?;
    }

    // Chain of sub folders below the root.
    let mut tree = vec![drive.root_folder_id];
    for level in 0..c.depth {
        let parent = *tree.last().unwrap();
        tree.push(
            insert_folder(&format!("sub-{level}-{tag}"), Some(parent))
                .await
                .map_err(e)?,
        );
    }

    let others = [admins[0].id, admins[1].id];
    for folder in &tree {
        let resolved = QuotaService::drive_for_folder(*folder).await.map_err(e)?;
        if resolved != Some(drive.id) {
            return Err(format!(
                "folder {folder} resolves to drive {resolved:?}, expected {}",
                drive.id
            ));
        }
        for user in others {
            let account = QuotaService::account_for(user, *folder).await.map_err(e)?;
            if account != QuotaAccount::Drive(drive.id) {
                return Err(format!(
                    "folder {folder} for user {user} charged to {account:?}, expected the drive"
                ));
            }
        }
    }

    // The creating admin is not recorded as the drive itself: a folder outside
    // every drive still belongs to the user.
    let outside = insert_folder(&format!("outside-{tag}"), Some(1)).await.map_err(e)?;
    let account = QuotaService::account_for(admin.id, outside).await.map_err(e)?;
    if account != QuotaAccount::User(admin.id) {
        return Err(format!("folder outside the drive resolved to {account:?}"));
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 51: Shared drive root folders are owned by the drive
#[test]
fn shared_drive_root_folders_are_owned_by_the_drive() {
    let cases = cases();
    let app = application();
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            insert_home().await.expect("home folder");
            let mut admins = Vec::new();
            for _ in 0..2 {
                let admin = insert_user().await.expect("admin");
                permissions::assign_role(admin.id, "admin").await.expect("role");
                admins.push(admin);
            }
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(&handle, &admins, c).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
