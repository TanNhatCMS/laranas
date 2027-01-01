//! "Them o dia" tu nguon cau hinh he thong, gioi han upload va thu muc theo o dia.
use app::models::{Folder, StorageDisk, User};
use app::services::access_grants;
use app::services::default_disk_seed::ensure_default_disk;
use app::services::permissions;
use app::services::storage::{StorageError, check_quota};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;

fn source_dir() -> String {
    let dir = std::env::temp_dir()
        .join("laranas-disk-sources-it")
        .join("local-source");
    std::fs::create_dir_all(&dir).unwrap();
    dir.to_string_lossy().into_owned()
}

fn with_sources() -> Application {
    let sources = serde_json::json!([
        { "key": "nas", "label": "NAS noi bo", "kind": "local", "mount_path": source_dir() },
        { "key": "r2", "kind": "r2", "bucket": "b", "account_id": "acc",
          "access_key": "AKIA", "secret_key": "very-secret-key", "api_token": "cf-token" },
        { "key": "bad", "kind": "smb" },
    ])
    .to_string();
    app::testing::configure()
        .with_env("DISK_SOURCES", sources.as_str())
        .create()
}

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

#[laravel::test(app = with_sources)]
async fn lists_configured_sources_without_secrets(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let res = app
        .post("/api/v1/admin/disk-sources")
        .acting_as(&admin)
        .json(json!({}))
        .await;
    res.assert_ok();
    let sources = res.json()["data"]["sources"].as_array().unwrap().clone();
    let keys: Vec<&str> = sources.iter().filter_map(|s| s["key"].as_str()).collect();
    assert!(keys.contains(&"nas"));
    assert!(keys.contains(&"r2"));
    assert!(!keys.contains(&"bad"), "unsupported kinds are skipped");
    let r2 = sources.iter().find(|s| s["key"] == "r2").unwrap();
    assert_eq!(r2["endpoint"], "https://acc.r2.cloudflarestorage.com");
    assert_eq!(r2["region"], "auto");
    assert_eq!(r2["capacity_api"], true);
    let body = res.json().to_string();
    assert!(!body.contains("very-secret-key"));
    assert!(!body.contains("cf-token"));
    Ok(())
}

#[laravel::test(app = with_sources)]
async fn creates_disk_from_source_with_upload_limit(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let post = |body: Value| app.post("/api/v1/admin/disks/create").acting_as(&admin).json(body);

    let res = post(json!({ "source": "nas", "quota_bytes": 1_048_576 })).await;
    res.assert_created();
    let disk = &res.json()["data"]["disk"];
    assert_eq!(disk["name"], "NAS noi bo");
    assert_eq!(disk["driver"], "local");
    assert_eq!(disk["provider"], "local");
    assert_eq!(disk["quota_bytes"], 1_048_576);

    post(json!({ "source": "missing" })).await.assert_not_found();
    post(json!({ "source": "nas", "quota_bytes": -5 }))
        .await
        .assert_bad_request();

    let id = disk["id"].as_u64().unwrap();
    let res = app
        .post("/api/v1/admin/disks/update")
        .acting_as(&admin)
        .json(json!({ "disk_id": id, "quota_bytes": null }))
        .await;
    res.assert_ok();
    assert!(res.json()["data"]["disk"]["quota_bytes"].is_null());
    Ok(())
}

#[laravel::test(app = with_sources)]
async fn creates_several_disks_from_typed_connection_details(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let post = |body: Value| app.post("/api/v1/admin/disks/create").acting_as(&admin).json(body);

    let first =
        post(json!({ "kind": "local", "name": "NAS 1", "mount_path": source_dir(), "quota_bytes": 2048 })).await;
    first.assert_created();
    let second = post(json!({ "kind": "local", "name": "NAS 2", "mount_path": source_dir() })).await;
    second.assert_created();
    assert_ne!(first.json()["data"]["disk"]["id"], second.json()["data"]["disk"]["id"]);
    assert_eq!(first.json()["data"]["disk"]["provider"], "local");
    assert_eq!(first.json()["data"]["disk"]["quota_bytes"], 2048);

    post(json!({ "kind": "sftp", "name": "X" })).await.assert_bad_request();
    post(json!({ "kind": "nope", "name": "X" })).await.assert_bad_request();
    post(json!({ "kind": "local", "mount_path": source_dir() }))
        .await
        .assert_bad_request();
    // S3 kinds need bucket, endpoint and both keys; the connection probe is not reached.
    post(json!({ "kind": "minio", "name": "M", "bucket": "b", "access_key": "k", "secret_key": "s" }))
        .await
        .assert_bad_request();
    post(json!({ "kind": "rustfs", "name": "R", "endpoint": "http://127.0.0.1:1", "bucket": "b" }))
        .await
        .assert_bad_request();
    Ok(())
}

#[laravel::test(app = with_sources)]
async fn quota_rejects_writes_over_the_limit(_app: Application) -> laravel::Result<()> {
    let disk = StorageDisk::factory().create().await?;
    assert!(check_quota(&disk, 10_000, 10_000).is_ok(), "no quota, no limit");
    let quota: i64 = 100;
    laravel::db::table("storage_disks")
        .filter(laravel::db::col("id").eq(disk.id))
        .update(laravel::db::values! { quota_bytes: quota })
        .await?;
    let disk = StorageDisk::find(disk.id).await?.expect("disk");
    assert!(check_quota(&disk, 60, 40).is_ok());
    match check_quota(&disk, 60, 41) {
        Err(StorageError::InsufficientSpace { free }) => assert_eq!(free, 40),
        other => panic!("expected 507, got {other:?}"),
    }
    Ok(())
}

#[laravel::test(app = with_sources)]
async fn creates_folder_on_disk_and_assigns_members(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    Folder::factory().root().create().await?;
    let member = create!(User {
        name: "Member",
        username: "member",
        password: "password",
    })
    .await?;
    let res = app
        .post("/api/v1/admin/disks/create")
        .acting_as(&admin)
        .json(json!({ "source": "nas", "name": "Kho NAS" }))
        .await;
    res.assert_created();
    let disk_id = res.json()["data"]["disk"]["id"].as_u64().unwrap();

    let res = app
        .post("/api/v1/admin/disks/folders/create")
        .acting_as(&admin)
        .json(json!({ "disk_id": disk_id, "name": "Phong ke toan" }))
        .await;
    res.assert_created();
    let folder_id = res.json()["data"]["folder"]["id"].as_u64().unwrap();
    assert_eq!(
        app::services::placement::choose_disk(folder_id).await?.id,
        disk_id,
        "files in the folder go to the disk"
    );

    let members = |role: Option<&str>| {
        app.post("/api/v1/admin/disks/folders/members")
            .acting_as(&admin)
            .json(json!({ "disk_id": disk_id, "folder_id": folder_id, "user_id": member.id, "role": role }))
    };
    members(Some("editor")).await.assert_ok();
    assert_eq!(
        access_grants::folder_relation(member.id, folder_id).await?,
        Some(access_grants::Relation::Editor)
    );
    members(Some("viewer")).await.assert_ok();
    assert_eq!(
        access_grants::folder_relation(member.id, folder_id).await?,
        Some(access_grants::Relation::Viewer)
    );
    members(Some("owner")).await.assert_bad_request();

    let res = app
        .post("/api/v1/admin/disks/folders")
        .acting_as(&admin)
        .json(json!({ "disk_id": disk_id }))
        .await;
    res.assert_ok();
    let folders = res.json()["data"]["folders"].as_array().unwrap().clone();
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0]["members"]["viewers"][0]["id"], member.id);

    members(None).await.assert_ok();
    assert_eq!(access_grants::folder_relation(member.id, folder_id).await?, None);

    app.post("/api/v1/admin/disks/folders/create")
        .acting_as(&admin)
        .json(json!({ "disk_id": disk_id, "name": "Phong ke toan" }))
        .await
        .assert_status(409);
    Ok(())
}
