//! Managers create their own shared drives (docs/ke-hoach-quan-ly-tao-nhom.md).

mod support;

use app::models::{Folder, User};
use app::services::quota::QuotaService;
use app::services::shared_drives::SharedDriveService;
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const GIB: i64 = 1 << 30;

fn two_drives() -> Application {
    app::testing::configure()
        .with_envs([("MANAGER_MAX_DRIVES", "2"), ("MANAGER_DRIVE_QUOTA_GB", "4")])
        .create()
}

fn disabled() -> Application {
    app::testing::configure()
        .with_envs([("MANAGER_MAX_DRIVES", "0")])
        .create()
}

async fn create(app: &Application, user: &User, name: &str) -> TestResponse {
    app.post("/api/v1/manager/drives/create")
        .acting_as(user)
        .json(json!({ "name": name }))
        .await
}

async fn creation(app: &Application, user: &User) -> Value {
    let response = app.post("/api/v1/manager/drives").acting_as(user).json(json!({})).await;
    response.assert_ok();
    response.json()["data"]["creation"].clone()
}

async fn drives_of(user: &User) -> laravel::Result<Vec<u64>> {
    Ok(SharedDriveService::list()
        .await?
        .iter()
        .filter(|drive| drive.created_by == user.id)
        .map(|drive| drive.root_folder_id)
        .collect())
}

async fn delete(app: &Application, user: &User, path: &str, folder_id: u64) -> TestResponse {
    app.post(format!("/api/v1/folders/{path}"))
        .acting_as(user)
        .json(json!({ "id": folder_id }))
        .await
}

#[laravel::test(app = two_drives)]
async fn a_manager_creates_drives_up_to_the_limit(app: Application) -> laravel::Result<()> {
    support::root_folder().await?;
    let admin = User::factory().admin().create().await?;
    let manager = User::factory().manager().create().await?;
    let given = support::shared_drive(&admin, "Given").await?;
    SharedDriveService::add_member(given.id, manager.id, "admin")
        .await
        .expect("add member");
    assert_eq!(creation(&app, &manager).await, json!({ "created": 0, "limit": 2 }));

    create(&app, &manager, "One").await.assert_ok();
    let one = SharedDriveService::list()
        .await?
        .into_iter()
        .find(|drive| drive.name == "One")
        .expect("drive");
    assert_eq!(one.created_by, manager.id);
    assert_eq!(QuotaService::drive_usage(one.id).await?.quota_bytes, 4 * GIB);
    let root = Folder::find_or_fail(one.root_folder_id).await?;
    assert_eq!(SharedDriveService::member_role(&root, &manager).await?, Some("admin"));
    let subject = one.root_folder_id.to_string();
    let logged =
        db::query!("SELECT COUNT(*) FROM activity_log WHERE description = 'drive_created' AND subject_id = {subject}")
            .scalar::<i64>()
            .await?;
    assert_eq!(logged, Some(1));

    create(&app, &manager, "Two").await.assert_ok();
    create(&app, &manager, "Three")
        .await
        .assert_forbidden()
        .assert_json(json!({ "message": "Bạn đã tạo đủ 2 drive. Hãy liên hệ admin nếu cần thêm." }));
    assert_eq!(creation(&app, &manager).await, json!({ "created": 2, "limit": 2 }));

    // Another manager has their own allowance.
    let other = User::factory().manager().create().await?;
    create(&app, &other, "Three").await.assert_ok();
    Ok(())
}

#[laravel::test(app = two_drives)]
async fn only_a_permanent_delete_by_an_admin_frees_a_slot(app: Application) -> laravel::Result<()> {
    support::root_folder().await?;
    let admin = User::factory().admin().create().await?;
    let manager = User::factory().manager().create().await?;
    create(&app, &manager, "One").await.assert_ok();
    create(&app, &manager, "Two").await.assert_ok();
    let root = drives_of(&manager).await?[0];

    delete(&app, &manager, "delete-permanently", root)
        .await
        .assert_forbidden();
    // Nor through a folder that holds the drive root.
    let home = Folder::home_id().await?.expect("home");
    Folder::find_or_fail(home)
        .await?
        .assign_roles_to_user(&manager, "admin")
        .await?;
    delete(&app, &manager, "delete-permanently", home)
        .await
        .assert_forbidden();
    delete(&app, &manager, "delete", root).await.assert_ok();
    create(&app, &manager, "Three").await.assert_forbidden();
    // A second delete of a trashed folder is a permanent one.
    delete(&app, &manager, "delete", root).await.assert_forbidden();
    assert_eq!(drives_of(&manager).await?.len(), 2);

    delete(&app, &admin, "delete", root).await.assert_ok();
    assert_eq!(drives_of(&manager).await?.len(), 1);
    create(&app, &manager, "Three").await.assert_ok();
    Ok(())
}

#[laravel::test(app = two_drives)]
async fn a_bad_name_is_refused_and_uses_no_slot(app: Application) -> laravel::Result<()> {
    support::root_folder().await?;
    let manager = User::factory().manager().create().await?;
    create(&app, &manager, "Taken").await.assert_ok();
    let root = drives_of(&manager).await?[0];

    for name in ["", "   ", "Taken", &"x".repeat(256)] {
        create(&app, &manager, name).await.assert_bad_request();
    }
    // The name of a trashed drive is still taken.
    delete(&app, &manager, "delete", root).await.assert_ok();
    create(&app, &manager, "Taken").await.assert_bad_request();
    assert_eq!(creation(&app, &manager).await, json!({ "created": 1, "limit": 2 }));
    Ok(())
}

#[laravel::test(app = two_drives)]
async fn members_cannot_create_and_admins_have_no_limit(app: Application) -> laravel::Result<()> {
    support::root_folder().await?;
    let admin = User::factory().admin().create().await?;
    let member = User::factory().member().create().await?;
    create(&app, &member, "Mine").await.assert_forbidden();
    for name in ["One", "Two", "Three"] {
        create(&app, &admin, name).await.assert_ok();
    }
    assert_eq!(creation(&app, &admin).await, json!({ "created": 3, "limit": null }));
    Ok(())
}

#[laravel::test(app = disabled)]
async fn a_zero_limit_turns_the_feature_off(app: Application) -> laravel::Result<()> {
    support::root_folder().await?;
    let manager = User::factory().manager().create().await?;
    create(&app, &manager, "One").await.assert_forbidden();
    assert_eq!(creation(&app, &manager).await, Value::Null);
    assert!(drives_of(&manager).await?.is_empty());
    Ok(())
}
