//! Admin routes for storage disks, migrations and placement rules (Req 1.3,
//! 1.4, 1.8, 1.10, 2.1, 4.2, 4.11, 5.1, 5.7, 5.8, 6.1, 6.7).

use app::models::{Folder, User};
use app::services::default_disk_seed::ensure_default_disk;
use app::services::permissions;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;

async fn make_admin() -> laravel::Result<User> {
    ensure_default_disk().await?;
    let user = create!(User {
        name: "Admin",
        username: "admin",
        password: "password",
    })
    .await?;
    permissions::assign_role(user.id, "admin").await?;
    Ok(user)
}

fn scratch_dir() -> String {
    let dir = std::env::temp_dir()
        .join("laranas-admin-disks-it")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    dir.to_string_lossy().into_owned()
}

async fn add_disk(app: &Application, admin: &User, name: &str) -> u64 {
    let res = app
        .post("/api/v1/admin/disks/create")
        .acting_as(admin)
        .json(json!({ "name": name, "driver": "local", "mount_path": scratch_dir() }))
        .await;
    res.assert_created();
    res.json()["data"]["disk"]["id"].as_u64().expect("disk id")
}

async fn default_disk_id(app: &Application, admin: &User) -> u64 {
    let res = app.post("/api/v1/admin/disks").acting_as(admin).json(json!({})).await;
    res.assert_ok();
    res.json()["data"]["disks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["is_default"] == true)
        .and_then(|d| d["id"].as_u64())
        .expect("default disk")
}

#[laravel::test]
async fn index_lists_disks_with_usage_and_no_secret(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let res = app.post("/api/v1/admin/disks").acting_as(&admin).json(json!({})).await;
    res.assert_ok();
    let disks = res.json()["data"]["disks"].as_array().unwrap().clone();
    assert!(!disks.is_empty());
    for disk in &disks {
        assert!(disk["usage"].is_object());
        assert!(disk["health"].is_object());
    }
    assert!(!res.json().to_string().contains("secret_key"));
    Ok(())
}

#[laravel::test]
async fn store_creates_local_disk_and_rejects_bad_input(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    add_disk(&app, &admin, "Disk A").await;

    let post = |body: Value| app.post("/api/v1/admin/disks/create").acting_as(&admin).json(body);
    post(json!({ "name": "X", "driver": "ftp" }))
        .await
        .assert_bad_request()
        .assert_json(json!({ "success": false }));
    post(json!({ "driver": "local", "mount_path": scratch_dir() }))
        .await
        .assert_bad_request();
    post(json!({ "name": "X", "driver": "local" }))
        .await
        .assert_bad_request();
    post(json!({ "name": "X", "driver": "local", "mount_path": "/no/such/dir/anywhere" }))
        .await
        .assert_bad_request();
    post(json!({ "name": "X", "driver": "s3" })).await.assert_bad_request();
    post(json!({ "name": "X", "driver": "s3", "bucket": "b", "access_key": "k" }))
        .await
        .assert_bad_request();
    Ok(())
}

#[laravel::test]
async fn update_renames_disk_and_reports_errors(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let id = add_disk(&app, &admin, "Disk A").await;
    let post = |body: Value| app.post("/api/v1/admin/disks/update").acting_as(&admin).json(body);

    let res = post(json!({ "disk_id": id, "name": "Renamed", "read_only": true })).await;
    res.assert_ok();
    assert_eq!(res.json()["data"]["disk"]["name"], "Renamed");
    assert_eq!(res.json()["data"]["disk"]["read_only"], true);

    post(json!({ "name": "x" })).await.assert_bad_request();
    post(json!({ "disk_id": id, "is_enabled": "yes" }))
        .await
        .assert_bad_request();

    post(json!({ "disk_id": 999_999, "name": "x" }))
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn destroy_removes_disk_and_blocks_default_and_rules(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let post = |body: Value| app.post("/api/v1/admin/disks/delete").acting_as(&admin).json(body);

    let id = add_disk(&app, &admin, "Disk A").await;
    post(json!({ "disk_id": id })).await.assert_ok();
    post(json!({ "disk_id": id })).await.assert_not_found();
    post(json!({})).await.assert_bad_request();

    let default_id = default_disk_id(&app, &admin).await;
    post(json!({ "disk_id": default_id })).await.assert_status(409);

    let with_rule = add_disk(&app, &admin, "Disk B").await;
    let folder = create!(Folder {
        name: "Root",
        folder_id: None::<u64>,
    })
    .await?;
    app.post("/api/v1/admin/placement-rules/create")
        .acting_as(&admin)
        .json(json!({ "disk_id": with_rule, "folder_id": folder.id }))
        .await
        .assert_created();
    let res = post(json!({ "disk_id": with_rule })).await;
    res.assert_status(409);
    assert_eq!(res.json()["success"], false);
    Ok(())
}

#[laravel::test]
async fn set_default_switches_the_default_disk(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let id = add_disk(&app, &admin, "Disk A").await;
    let post = |body: Value| app.post("/api/v1/admin/disks/default").acting_as(&admin).json(body);

    post(json!({ "disk_id": id })).await.assert_ok();
    assert_eq!(default_disk_id(&app, &admin).await, id);
    post(json!({ "disk_id": 999_999 })).await.assert_not_found();
    post(json!({})).await.assert_bad_request();
    Ok(())
}

#[laravel::test]
async fn rescan_reports_without_changing_data(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let id = add_disk(&app, &admin, "Disk A").await;
    let post = |body: Value| app.post("/api/v1/admin/disks/rescan").acting_as(&admin).json(body);

    let res = post(json!({ "disk_id": id })).await;
    res.assert_ok();
    assert_eq!(res.json()["data"]["report"]["orphan_db"], json!([]));
    assert_eq!(res.json()["data"]["report"]["orphan_disk"], json!([]));
    post(json!({ "disk_id": 999_999 })).await.assert_not_found();
    post(json!({})).await.assert_bad_request();
    Ok(())
}

#[laravel::test]
async fn usage_returns_disk_usage(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let id = add_disk(&app, &admin, "Disk A").await;
    let post = |body: Value| app.post("/api/v1/admin/disks/usage").acting_as(&admin).json(body);

    let res = post(json!({ "disk_id": id })).await;
    res.assert_ok();
    let data = &res.json()["data"];
    assert_eq!(data["disk_id"], id);
    assert!(data["usage"]["used"].is_u64());
    assert_eq!(data["usage"]["files_count"], 0);
    post(json!({ "disk_id": 999_999 })).await.assert_not_found();
    post(json!({})).await.assert_bad_request();
    Ok(())
}

#[laravel::test]
async fn migrate_queues_job_and_cancel_stops_it(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let source = add_disk(&app, &admin, "Source").await;
    let target = add_disk(&app, &admin, "Target").await;
    let _queue = laravel::queue::fake();
    let migrate = |body: Value| app.post("/api/v1/admin/disks/migrate").acting_as(&admin).json(body);

    let res = migrate(json!({ "source_disk_id": source, "target_disk_id": target })).await;
    res.assert_created();
    assert_eq!(res.json()["data"]["migration"]["status"], "queued");
    let migration_id = res.json()["data"]["migration"]["id"].as_u64().unwrap();

    migrate(json!({ "source_disk_id": source, "target_disk_id": source }))
        .await
        .assert_bad_request();
    migrate(json!({ "source_disk_id": source, "target_disk_id": 999_999 }))
        .await
        .assert_not_found();
    migrate(json!({ "source_disk_id": source, "target_disk_id": target }))
        .await
        .assert_status(409);
    migrate(json!({ "source_disk_id": source })).await.assert_bad_request();

    let show = app
        .post("/api/v1/admin/disks/migrations/list")
        .acting_as(&admin)
        .json(json!({ "migration_id": migration_id }))
        .await;
    show.assert_ok();
    assert_eq!(show.json()["data"]["migration"]["id"], migration_id);
    let list = app
        .post("/api/v1/admin/disks/migrations/list")
        .acting_as(&admin)
        .json(json!({ "disk_id": target }))
        .await;
    list.assert_ok();
    assert_eq!(list.json()["data"]["migrations"].as_array().unwrap().len(), 1);
    app.post("/api/v1/admin/disks/migrations/list")
        .acting_as(&admin)
        .json(json!({ "migration_id": 999_999 }))
        .await
        .assert_not_found();

    let cancel = |body: Value| {
        app.post("/api/v1/admin/disks/migrations/cancel")
            .acting_as(&admin)
            .json(body)
    };
    let res = cancel(json!({ "migration_id": migration_id })).await;
    res.assert_ok();
    assert_eq!(res.json()["data"]["migration"]["status"], "cancelled");
    cancel(json!({ "migration_id": migration_id })).await.assert_status(409);
    cancel(json!({ "migration_id": 999_999 })).await.assert_not_found();
    cancel(json!({})).await.assert_bad_request();
    Ok(())
}

#[laravel::test]
async fn placement_rules_lifecycle_and_validation(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let disk = add_disk(&app, &admin, "Disk A").await;
    let folder = create!(Folder {
        name: "Root",
        folder_id: None::<u64>,
    })
    .await?;
    let store = |body: Value| {
        app.post("/api/v1/admin/placement-rules/create")
            .acting_as(&admin)
            .json(body)
    };

    let res = store(json!({ "disk_id": disk, "folder_id": folder.id })).await;
    res.assert_created();
    let rule_id = res.json()["data"]["placement_rule"]["id"].as_u64().unwrap();

    store(json!({ "disk_id": disk, "folder_id": folder.id }))
        .await
        .assert_status(409);
    store(json!({ "disk_id": disk })).await.assert_bad_request();
    store(json!({ "disk_id": disk, "folder_id": folder.id, "shared_drive_id": 1 }))
        .await
        .assert_bad_request();
    store(json!({ "disk_id": disk, "folder_id": "x" }))
        .await
        .assert_bad_request();
    store(json!({ "folder_id": folder.id })).await.assert_bad_request();
    store(json!({ "disk_id": 999_999, "folder_id": folder.id }))
        .await
        .assert_not_found();
    store(json!({ "disk_id": disk, "folder_id": 999_999 }))
        .await
        .assert_not_found();
    store(json!({ "disk_id": disk, "shared_drive_id": 999_999 }))
        .await
        .assert_not_found();

    let list = app
        .post("/api/v1/admin/placement-rules")
        .acting_as(&admin)
        .json(json!({}))
        .await;
    list.assert_ok();
    let rules = list.json()["data"]["placement_rules"].as_array().unwrap().clone();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0]["id"], rule_id);

    let destroy = |body: Value| {
        app.post("/api/v1/admin/placement-rules/delete")
            .acting_as(&admin)
            .json(body)
    };
    destroy(json!({ "id": rule_id })).await.assert_ok();
    destroy(json!({ "id": rule_id })).await.assert_not_found();
    destroy(json!({})).await.assert_bad_request();
    Ok(())
}
