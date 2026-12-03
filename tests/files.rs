use app::models::{File, Folder, User};
use app::services::permissions;
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::storage;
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

async fn make_root() -> laravel::Result<Folder> {
    create!(Folder {
        name: "Home",
        folder_id: None::<i64>,
    })
    .await
}

async fn make_file(folder_id: i64, user_id: i64, name: &str) -> laravel::Result<File> {
    create!(File {
        name: Some(name.to_string()),
        path: Some(format!("files/{name}")),
        file_type: "image".to_string(),
        size: "70".to_string(),
        folder_id: folder_id,
        user_id: user_id,
    })
    .await
}

/// Tao folder qua API (de chay `init_authored_folder` + gan role admin
/// cho nguoi tao, nhu luong that).
async fn create_folder_via_api(app: &Application, admin: &User, parent_id: i64, name: &str) -> i64 {
    let res = app
        .post("/api/folders/create")
        .acting_as(admin)
        .json(json!({ "name": name, "id": parent_id }))
        .await;
    res.assert_ok();
    res.json()["data"]["folder"]["id"]
        .as_i64()
        .expect("folder id trong response")
}

#[laravel::test]
async fn admin_can_upload_png_file(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let admin = make_admin().await?;
    let root = make_root().await?;
    let res = app
        .post("/api/file/upload")
        .acting_as(&admin)
        .attach("files[]", Attachment::fake_image("dot.png", 1, 1))
        .form([
            ("folder_id", root.id.to_string()),
            ("type", "image".to_string()),
            ("path", "_".to_string()),
        ])
        .await;
    res.assert_ok();
    res.assert_json(json!({ "message": "Tải lên thành công!", "data": { "files": [{ "name": "dot.png" }] } }));
    disk.assert_exists("files/dot.png").await;
    let stored = File::query()
        .filter(File::name.eq("dot.png") & File::folder_id.eq(root.id))
        .first()
        .await?;
    assert!(stored.is_some(), "file phai co trong DB sau upload");
    Ok(())
}

#[laravel::test]
async fn upload_rejects_disallowed_mime(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let admin = make_admin().await?;
    let root = make_root().await?;
    app.post("/api/file/upload")
        .acting_as(&admin)
        .attach("files[]", Attachment::fake("notes.txt", 1))
        .form([
            ("folder_id", root.id.to_string()),
            ("type", "document".to_string()),
            ("path", "_".to_string()),
        ])
        .await
        .assert_bad_request()
        .assert_json(json!({ "success": false }));
    disk.assert_missing("files/notes.txt").await;
    assert!(
        File::query()
            .filter(File::name.eq("notes.txt"))
            .first()
            .await?
            .is_none(),
        "file bi tu choi MIME khong duoc ghi DB (lech co chu y §4.8)"
    );
    Ok(())
}

#[laravel::test]
async fn upload_link_json_succeeds_and_bad_url_fails(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    app.post("/api/file/upload")
        .acting_as(&admin)
        .json(json!({
            "path": "https://example.com/doc.pdf",
            "name": "Tai lieu ngoai",
            "folder_id": root.id,
            "type": "link",
        }))
        .await
        .assert_ok()
        .assert_json(json!({ "message": "Tải lên thành công!" }));
    app.post("/api/file/upload")
        .acting_as(&admin)
        .json(json!({
            "path": "not-a-url",
            "name": "Link hong",
            "folder_id": root.id,
            "type": "link",
        }))
        .await
        .assert_bad_request();
    Ok(())
}

#[laravel::test]
async fn file_update_renames_and_moves_to_another_folder(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let folder_a = create_folder_via_api(&app, &admin, root.id, "Thu muc A").await;
    let folder_b = create_folder_via_api(&app, &admin, root.id, "Thu muc B").await;
    let file = make_file(folder_a, admin.id, "anh.png").await?;

    let res = app
        .post("/api/file/update")
        .acting_as(&admin)
        .json(json!({ "id": file.id, "name": "anh-moi.png", "folder_id": folder_b }))
        .await;
    res.assert_ok();
    res.assert_json(json!({ "message": "Tập tin đã được cập nhật!" }));

    let moved = app
        .post("/api/file")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await;
    moved.assert_ok();
    assert_eq!(
        moved.json()["data"]["file"]["folder_id"].as_i64(),
        Some(folder_b),
        "file phai nam trong folder dich sau khi doi folder"
    );
    assert_eq!(moved.json()["data"]["file"]["name"].as_str(), Some("anh-moi.png"));
    Ok(())
}

#[laravel::test]
async fn file_update_duplicate_name_in_target_folder_returns_400(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let file_a = make_file(root.id, admin.id, "trung.png").await?;
    let _file_b = make_file(root.id, admin.id, "khac.png").await?;
    app.post("/api/file/update")
        .acting_as(&admin)
        .json(json!({ "id": file_a.id, "name": "khac.png" }))
        .await
        .assert_bad_request()
        .assert_json(json!({ "success": false }));
    Ok(())
}

#[laravel::test]
async fn file_soft_delete_restore_and_permanent_delete(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let file = make_file(root.id, admin.id, "tam.png").await?;

    // Xoa mem -> khong doc duoc nua, nhung co trong trash.
    app.post("/api/file/delete")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await
        .assert_ok();
    app.post("/api/file")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await
        .assert_not_found();
    let trash = app.post("/api/trash").acting_as(&admin).json(json!({})).await;
    trash.assert_ok();
    assert!(
        trash.json()["data"]["trash"]["files"]
            .as_array()
            .is_some_and(|files| files.iter().any(|f| f["id"].as_i64() == Some(file.id))),
        "file da xoa mem phai xuat hien trong trash"
    );

    // Khoi phuc -> doc lai duoc.
    app.post("/api/file/restore")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await
        .assert_ok();
    app.post("/api/file")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await
        .assert_ok();

    // Xoa mem lan nua roi xoa vinh vien -> 404 vinh vien.
    app.post("/api/file/delete")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await
        .assert_ok();
    app.post("/api/file/delete-permanently")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await
        .assert_ok();
    app.post("/api/file")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn file_shortcut_set_unset_duplicate_and_missing(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let file = make_file(root.id, admin.id, "ghim.png").await?;

    app.post("/api/file/set-shortcut")
        .acting_as(&admin)
        .json(json!({ "file_id": file.id, "shortcut": true }))
        .await
        .assert_ok();
    // Dat trung -> 400.
    app.post("/api/file/set-shortcut")
        .acting_as(&admin)
        .json(json!({ "file_id": file.id, "shortcut": true }))
        .await
        .assert_bad_request();
    // Go -> my-shortcut khong con file nay.
    app.post("/api/file/set-shortcut")
        .acting_as(&admin)
        .json(json!({ "file_id": file.id, "shortcut": false }))
        .await
        .assert_ok();
    let shortcuts = app
        .post("/api/auth/my-shortcut")
        .acting_as(&admin)
        .json(json!({}))
        .await;
    shortcuts.assert_ok();
    assert_eq!(shortcuts.json()["data"]["files"].as_array().map(|a| a.len()), Some(0));
    // Go khi chua co -> 404.
    app.post("/api/file/set-shortcut")
        .acting_as(&admin)
        .json(json!({ "file_id": file.id, "shortcut": false }))
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn guests_cannot_read_file_and_missing_file_is_404(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let file = make_file(root.id, admin.id, "rieng.png").await?;
    app.post("/api/file")
        .json(json!({ "id": file.id }))
        .await
        .assert_unauthorized();
    app.post("/api/file")
        .acting_as(&admin)
        .json(json!({ "id": 999_999 }))
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn getfile_missing_path_returns_success_false(app: Application) -> laravel::Result<()> {
    // Ke-hoach §5.2: khong thay file -> `{success:false, message: ...}`
    // voi status 200 (giu nhu goc).
    let admin = make_admin().await?;
    let res = app
        .post("/api/getfile")
        .acting_as(&admin)
        .json(json!({ "path": "khong-co.png" }))
        .await;
    res.assert_ok();
    assert_eq!(
        res.json()["success"].as_bool(),
        Some(false),
        "getfile khong thay file phai tra success:false o top-level"
    );
    Ok(())
}

#[laravel::test]
async fn folder_file_search_finds_file_by_name(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let _file = make_file(root.id, admin.id, "bao-cao-quy-1.png").await?;
    let res = app
        .post("/api/folders/file-search")
        .acting_as(&admin)
        .json(json!({ "id": root.id, "name": "quy-1" }))
        .await;
    res.assert_ok();
    assert!(
        res.json()["data"]["files"]
            .as_array()
            .is_some_and(|files| files.iter().any(|f| f["name"].as_str() == Some("bao-cao-quy-1.png"))),
        "file-search phai tim thay file theo ten"
    );
    Ok(())
}
