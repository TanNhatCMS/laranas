use app::models::{Folder, User};
use app::services::permissions;
use laravel::model::create;
use laravel::testing::prelude::*;

async fn make_admin() -> laravel::Result<User> {
    let user = create!(User {
        name: "Admin",
        username: "admin",
        password: "password",
    })
    .await?;
    permissions::assign_role(user.id, "admin").await?;
    Ok(user)
}

/// Folder goc. DB test duoc refresh moi test nen folder dau tien co id=1.
async fn make_root() -> laravel::Result<Folder> {
    create!(Folder {
        name: "Home",
        folder_id: None::<u64>,
    })
    .await
}

#[laravel::test]
async fn admin_can_create_and_read_a_folder(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let created = app
        .post("/api/v1/folders/create")
        .acting_as(&admin)
        .json(json!({ "name": "Bao cao", "id": root.id }))
        .await;
    created.assert_ok();
    let folder_id = created.json()["data"]["folder"]["id"]
        .as_u64()
        .expect("folder id trong response");

    app.post("/api/v1/folders")
        .acting_as(&admin)
        .json(json!({ "id": folder_id }))
        .await
        .assert_ok()
        .assert_json(json!({ "success": true, "data": { "folders": { "name": "Bao cao" } } }));
    Ok(())
}

#[laravel::test]
async fn folder_names_must_be_unique_within_a_parent(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let body = json!({ "name": "Trung ten", "id": root.id });
    app.post("/api/v1/folders/create")
        .acting_as(&admin)
        .json(body.clone())
        .await
        .assert_ok();
    app.post("/api/v1/folders/create")
        .acting_as(&admin)
        .json(body)
        .await
        .assert_bad_request()
        .assert_json(json!({ "success": false }));
    Ok(())
}

#[laravel::test]
async fn folder_soft_delete_restore_and_permanent_delete(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let folder = create!(Folder {
        name: "Tam",
        folder_id: Some(root.id),
    })
    .await?;

    // Xoa mem -> vao thung rac.
    app.post("/api/v1/folders/delete")
        .acting_as(&admin)
        .json(json!({ "id": folder.id }))
        .await
        .assert_ok();
    app.post("/api/v1/trash")
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_ok()
        .assert_json(json!({ "success": true }));

    // Khoi phuc -> mo lai duoc.
    app.post("/api/v1/folders/restore")
        .acting_as(&admin)
        .json(json!({ "id": folder.id }))
        .await
        .assert_ok();
    app.post("/api/v1/folders")
        .acting_as(&admin)
        .json(json!({ "id": folder.id }))
        .await
        .assert_ok();

    // Xoa mem lan nua roi xoa vinh vien -> khong mo duoc nua.
    app.post("/api/v1/folders/delete")
        .acting_as(&admin)
        .json(json!({ "id": folder.id }))
        .await
        .assert_ok();
    app.post("/api/v1/folders/delete-permanently")
        .acting_as(&admin)
        .json(json!({ "id": folder.id }))
        .await
        .assert_ok();
    app.post("/api/v1/folders")
        .acting_as(&admin)
        .json(json!({ "id": folder.id }))
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn folder_shortcut_can_be_set_and_unset(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    app.post("/api/v1/folders/set-shortcut")
        .acting_as(&admin)
        .json(json!({ "folder_id": root.id, "shortcut": true }))
        .await
        .assert_ok()
        .assert_json(json!({ "success": true }));
    app.post("/api/v1/folders/set-shortcut")
        .acting_as(&admin)
        .json(json!({ "folder_id": root.id, "shortcut": false }))
        .await
        .assert_ok();
    app.post("/api/v1/auth/my-shortcut")
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_ok()
        .assert_json(json!({ "success": true, "data": { "folders": [] } }));
    Ok(())
}

#[laravel::test]
async fn getfile_returns_a_signed_view_url_for_a_basename(app: Application) -> laravel::Result<()> {
    use app::models::File;
    let admin = make_admin().await?;
    let root = make_root().await?;
    let file = create!(File {
        name: Some("dot.png".to_string()),
        path: Some("files/dot.png".to_string()),
        file_type: "image".to_string(),
        size: "70".to_string(),
        folder_id: root.id,
        user_id: admin.id,
    })
    .await?;
    let _ = file;
    // FE gui basename (strip `files/`), nhu Angular goc.
    let res = app
        .post("/api/v1/getfile")
        .acting_as(&admin)
        .json(json!({ "path": "dot.png" }))
        .await;
    res.assert_ok();
    let url = res.json()["data"]["url"]
        .as_str()
        .expect("signed url trong response")
        .to_owned();
    assert!(url.contains("/view/"), "url phai tro toi /view/: {url}");
    Ok(())
}

#[laravel::test]
async fn guests_cannot_list_folders(app: Application) {
    app.post("/api/v1/folders")
        .json(json!({ "id": 1 }))
        .await
        .assert_unauthorized();
}
