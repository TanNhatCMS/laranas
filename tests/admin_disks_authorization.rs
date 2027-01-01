//! Feature: laranas-feature-proposals, Property 3: every admin disk route
//! rejects users who are not Admin and leaves `storage_disks`,
//! `disk_migrations` and `placement_rules` unchanged.
//!
//! **Validates: Requirements 1.8, 16.4**

use app::models::{DiskMigration, Folder, PlacementRule, StorageDisk, User};
use app::services::access_grants;
use app::services::default_disk_seed::ensure_default_disk;
use app::services::permissions;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;

const PREFIX: &str = "/api/v1/admin";

struct Fixture {
    admin: User,
    default_disk: u64,
    disk_a: u64,
    disk_b: u64,
    disk_c: u64,
    disk_d: u64,
    migration: u64,
    rule: u64,
    folder: u64,
    other_folder: u64,
}

type DiskRow = (u64, String, String, Value, bool, bool, bool);
type MigrationRow = (u64, u64, u64, String, i64, i64, i64, i64);
type RuleRow = (u64, Option<u64>, Option<u64>, u64);

#[derive(Debug, PartialEq)]
struct Snapshot {
    counts: (i64, i64, i64),
    disks: Vec<DiskRow>,
    migration: MigrationRow,
    rule: RuleRow,
}

fn scratch_dir() -> String {
    let dir = std::env::temp_dir()
        .join("laranas-admin-disks-authz")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    dir.to_string_lossy().into_owned()
}

async fn make_user(name: &str, roles: &[String]) -> laravel::Result<User> {
    let user = create!(User {
        name: name,
        username: name,
        password: "password",
    })
    .await?;
    for role in roles {
        permissions::assign_role(user.id, role).await?;
    }
    Ok(user)
}

async fn add_disk(app: &Application, admin: &User, name: &str) -> u64 {
    let res = app
        .post(format!("{PREFIX}/disks/create"))
        .acting_as(admin)
        .json(json!({ "name": name, "driver": "local", "mount_path": scratch_dir() }))
        .await;
    res.assert_created();
    res.json()["data"]["disk"]["id"].as_u64().expect("disk id")
}

async fn fixture(app: &Application) -> laravel::Result<Fixture> {
    ensure_default_disk().await?;
    let admin = make_user("admin", &["admin".to_owned()]).await?;
    let yes = true;
    let default_disk = db::query!("SELECT id FROM storage_disks WHERE is_default = {yes}")
        .scalar::<u64>()
        .await?
        .expect("default disk");
    let disk_a = add_disk(app, &admin, "Disk A").await;
    let disk_b = add_disk(app, &admin, "Disk B").await;
    let disk_c = add_disk(app, &admin, "Disk C").await;
    let disk_d = add_disk(app, &admin, "Disk D").await;
    let folder = create!(Folder {
        name: "Root",
        folder_id: None::<u64>,
    })
    .await?
    .id;
    let other_folder = create!(Folder {
        name: "Other",
        folder_id: None::<u64>,
    })
    .await?
    .id;

    let res = app
        .post(format!("{PREFIX}/disks/migrate"))
        .acting_as(&admin)
        .json(json!({ "source_disk_id": disk_a, "target_disk_id": disk_b }))
        .await;
    res.assert_created();
    let migration = res.json()["data"]["migration"]["id"].as_u64().unwrap();

    let res = app
        .post(format!("{PREFIX}/placement-rules/create"))
        .acting_as(&admin)
        .json(json!({ "disk_id": disk_a, "folder_id": folder }))
        .await;
    res.assert_created();
    let rule = res.json()["data"]["placement_rule"]["id"].as_u64().unwrap();

    Ok(Fixture {
        admin,
        default_disk,
        disk_a,
        disk_b,
        disk_c,
        disk_d,
        migration,
        rule,
        folder,
        other_folder,
    })
}

async fn count(table: &str) -> i64 {
    let count = match table {
        "storage_disks" => db::query!("SELECT COUNT(*) FROM storage_disks").scalar::<i64>().await,
        "disk_migrations" => db::query!("SELECT COUNT(*) FROM disk_migrations").scalar::<i64>().await,
        _ => db::query!("SELECT COUNT(*) FROM placement_rules").scalar::<i64>().await,
    };
    count.unwrap().unwrap_or(0)
}

async fn snapshot(f: &Fixture) -> Snapshot {
    let mut disks = Vec::new();
    for id in [f.default_disk, f.disk_a, f.disk_b, f.disk_c, f.disk_d] {
        let d = StorageDisk::find(id).await.unwrap().expect("disk exists");
        disks.push((
            d.id,
            d.name,
            d.driver,
            d.config,
            d.is_default,
            d.is_enabled,
            d.read_only,
        ));
    }
    let m = DiskMigration::find(f.migration)
        .await
        .unwrap()
        .expect("migration exists");
    let r = PlacementRule::find(f.rule).await.unwrap().expect("rule exists");
    Snapshot {
        counts: (
            count("storage_disks").await,
            count("disk_migrations").await,
            count("placement_rules").await,
        ),
        disks,
        migration: (
            m.id,
            m.source_disk_id,
            m.target_disk_id,
            m.status,
            m.total_files,
            m.moved_files,
            m.failed_files,
            m.bytes_moved,
        ),
        rule: (r.id, r.folder_id, r.shared_drive_id, r.disk_id),
    }
}

/// Valid bodies: each would succeed if the caller were Admin.
fn body(f: &Fixture, route: &str) -> Value {
    match route {
        "/disks" | "/placement-rules" => json!({}),
        "/disks/create" => json!({ "name": "New", "driver": "local", "mount_path": scratch_dir() }),
        "/disks/update" => json!({ "disk_id": f.disk_a, "name": "Renamed", "read_only": true }),
        "/disks/delete" => json!({ "disk_id": f.disk_d }),
        "/disks/default" => json!({ "disk_id": f.disk_a }),
        "/disks/rescan" | "/disks/usage" => json!({ "disk_id": f.disk_a }),
        "/disks/migrate" => json!({ "source_disk_id": f.disk_c, "target_disk_id": f.disk_b }),
        "/disks/migrations/list" | "/disks/migrations/cancel" => json!({ "migration_id": f.migration }),
        "/placement-rules/create" => json!({ "disk_id": f.disk_b, "folder_id": f.other_folder }),
        "/placement-rules/delete" => json!({ "id": f.rule }),
        other => panic!("unknown route {other}"),
    }
}

async fn assert_rejected(app: &Application, route: &str) -> laravel::Result<()> {
    let _queue = laravel::queue::fake();
    let f = fixture(app).await?;
    let uri = format!("{PREFIX}{route}");
    let payload = body(&f, route);

    let member = make_user("member", &[]).await?;
    let manager = make_user("manager", &["manager".to_owned()]).await?;
    let folder_only = make_user("folder-only", &[]).await?;
    access_grants::add(
        access_grants::Object::Folder(f.folder),
        folder_only.id,
        access_grants::Relation::Admin,
    )
    .await?;
    let before = snapshot(&f).await;

    let guest = app.post(&uri).json(payload.clone()).await;
    assert_eq!(guest.status().as_u16(), 401, "guest {route}");
    assert_eq!(snapshot(&f).await, before, "guest changed data on {route}");

    for (label, user) in [
        ("member", &member),
        ("manager", &manager),
        ("folder-only", &folder_only),
    ] {
        let res = app.post(&uri).acting_as(user).json(payload.clone()).await;
        assert_eq!(res.status().as_u16(), 403, "{label} {route}");
        assert_eq!(snapshot(&f).await, before, "{label} changed data on {route}");
    }
    Ok(())
}

macro_rules! rejects_non_admin {
    ($($name:ident => $route:expr),+ $(,)?) => {
        $(
            #[laravel::test]
            async fn $name(app: Application) -> laravel::Result<()> {
                assert_rejected(&app, $route).await
            }
        )+
    };
}

rejects_non_admin! {
    disks_index_rejects_non_admin => "/disks",
    disks_create_rejects_non_admin => "/disks/create",
    disks_update_rejects_non_admin => "/disks/update",
    disks_delete_rejects_non_admin => "/disks/delete",
    disks_default_rejects_non_admin => "/disks/default",
    disks_rescan_rejects_non_admin => "/disks/rescan",
    disks_usage_rejects_non_admin => "/disks/usage",
    disks_migrate_rejects_non_admin => "/disks/migrate",
    migrations_list_rejects_non_admin => "/disks/migrations/list",
    migrations_cancel_rejects_non_admin => "/disks/migrations/cancel",
    placement_rules_index_rejects_non_admin => "/placement-rules",
    placement_rules_create_rejects_non_admin => "/placement-rules/create",
    placement_rules_delete_rejects_non_admin => "/placement-rules/delete",
}

#[laravel::test]
async fn control_admin_succeeds_with_the_same_bodies(app: Application) -> laravel::Result<()> {
    let _queue = laravel::queue::fake();
    let f = fixture(&app).await?;
    for route in [
        "/disks",
        "/disks/create",
        "/disks/update",
        "/disks/default",
        "/disks/rescan",
        "/disks/usage",
        "/disks/migrate",
        "/disks/migrations/list",
        "/disks/migrations/cancel",
        "/placement-rules",
        "/placement-rules/create",
        "/placement-rules/delete",
        "/disks/delete",
    ] {
        let res = app
            .post(format!("{PREFIX}{route}"))
            .acting_as(&f.admin)
            .json(body(&f, route))
            .await;
        let status = res.status().as_u16();
        assert!((200..300).contains(&status), "admin {route} got {status}");
    }
    Ok(())
}
