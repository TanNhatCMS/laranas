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
        folder_id: None::<u64>,
    })
    .await
}

async fn make_file(folder_id: u64, user_id: u64, name: &str) -> laravel::Result<File> {
    create!(File {
        name: Some(name.to_string()),
        path: Some(format!("files/{name}")),
        file_type: "image".to_string(),
        size: 70,
        folder_id: folder_id,
        user_id: user_id,
    })
    .await
}

/// Tao folder qua API (de chay `init_authored_folder` + gan role admin
/// cho nguoi tao, nhu luong that).
async fn create_folder_via_api(app: &Application, admin: &User, parent_id: u64, name: &str) -> u64 {
    let res = app
        .post("/api/v1/folders/create")
        .acting_as(admin)
        .json(json!({ "name": name, "id": parent_id }))
        .await;
    res.assert_ok();
    res.json()["data"]["folder"]["id"]
        .as_u64()
        .expect("folder id trong response")
}

#[laravel::test]
async fn admin_can_upload_png_file(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let admin = make_admin().await?;
    let root = make_root().await?;
    let res = app
        .post("/api/v1/file/upload")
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
    app.post("/api/v1/file/upload")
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
    app.post("/api/v1/file/upload")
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
    app.post("/api/v1/file/upload")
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
        .post("/api/v1/file/update")
        .acting_as(&admin)
        .json(json!({ "id": file.id, "name": "anh-moi.png", "folder_id": folder_b }))
        .await;
    res.assert_ok();
    res.assert_json(json!({ "message": "Tập tin đã được cập nhật!" }));

    let moved = app
        .post("/api/v1/file")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await;
    moved.assert_ok();
    assert_eq!(
        moved.json()["data"]["file"]["folder_id"].as_u64(),
        Some(folder_b),
        "file phai nam trong folder dich sau khi doi folder"
    );
    assert_eq!(moved.json()["data"]["file"]["name"].as_str(), Some("anh-moi.png"));
    Ok(())
}

#[laravel::test]
async fn file_update_changes_the_path_of_links_only(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let root = make_root().await?;
    let folder = Folder::factory().child_of(&root).authored(&owner).create().await?;
    let picture = File::factory()
        .for_(File::folder, &folder)
        .for_(File::user, &owner)
        .image()
        .with_path("files/mine.png")
        .create()
        .await?;
    let link = File::factory()
        .for_(File::folder, &folder)
        .for_(File::user, &owner)
        .state(|file, _| file.file_type("link"))
        .with_path("https://example.com/old")
        .create()
        .await?;

    for (file, path) in [
        (&picture, "files/of-someone-else.png"),
        (&link, "https://example.com/new"),
    ] {
        app.post("/api/v1/file/update")
            .acting_as(&owner)
            .json(json!({ "id": file.id, "name": file.name, "path": path }))
            .await
            .assert_ok();
    }
    assert_eq!(File::find_or_fail(picture.id).await?.path, picture.path);
    assert_eq!(
        File::find_or_fail(link.id).await?.path.as_deref(),
        Some("https://example.com/new")
    );
    Ok(())
}

#[laravel::test]
async fn file_update_duplicate_name_in_target_folder_returns_400(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let file_a = make_file(root.id, admin.id, "trung.png").await?;
    let _file_b = make_file(root.id, admin.id, "khac.png").await?;
    app.post("/api/v1/file/update")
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
    app.post("/api/v1/file/delete")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await
        .assert_ok();
    app.post("/api/v1/file")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await
        .assert_not_found();
    let trash = app.post("/api/v1/trash").acting_as(&admin).json(json!({})).await;
    trash.assert_ok();
    assert!(
        trash.json()["data"]["trash"]["files"]
            .as_array()
            .is_some_and(|files| files.iter().any(|f| f["id"].as_u64() == Some(file.id))),
        "file da xoa mem phai xuat hien trong trash"
    );

    // Khoi phuc -> doc lai duoc.
    app.post("/api/v1/file/restore")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await
        .assert_ok();
    app.post("/api/v1/file")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await
        .assert_ok();

    // Xoa mem lan nua roi xoa vinh vien -> 404 vinh vien.
    app.post("/api/v1/file/delete")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await
        .assert_ok();
    app.post("/api/v1/file/delete-permanently")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await
        .assert_ok();
    app.post("/api/v1/file")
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

    app.post("/api/v1/file/set-shortcut")
        .acting_as(&admin)
        .json(json!({ "file_id": file.id, "shortcut": true }))
        .await
        .assert_ok();
    // Dat trung -> 400.
    app.post("/api/v1/file/set-shortcut")
        .acting_as(&admin)
        .json(json!({ "file_id": file.id, "shortcut": true }))
        .await
        .assert_bad_request();
    // Go -> my-shortcut khong con file nay.
    app.post("/api/v1/file/set-shortcut")
        .acting_as(&admin)
        .json(json!({ "file_id": file.id, "shortcut": false }))
        .await
        .assert_ok();
    let shortcuts = app
        .post("/api/v1/auth/my-shortcut")
        .acting_as(&admin)
        .json(json!({}))
        .await;
    shortcuts.assert_ok();
    assert_eq!(shortcuts.json()["data"]["files"].as_array().map(|a| a.len()), Some(0));
    // Go khi chua co -> 404.
    app.post("/api/v1/file/set-shortcut")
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
    app.post("/api/v1/file")
        .json(json!({ "id": file.id }))
        .await
        .assert_unauthorized();
    app.post("/api/v1/file")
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
        .post("/api/v1/getfile")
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
        .post("/api/v1/folders/file-search")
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

/// PNG gia: 8 byte signature PNG that + zero dem — `guess_mime` nhan ra
/// `image/png` qua magic bytes (xem `src/http/handlers/files.rs`), khong
/// can anh that. Sinh trong test, khong commit file lon.
fn png_bytes(size: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; size];
    bytes[..8].copy_from_slice(&[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
    bytes
}

/// App voi `UPLOAD_MAX_SIZE_MB=1` — chung minh wiring env -> `LimitUploads`
/// (ke-hoach-body-accept §6.1). Macro `#[laravel::test]` ho tro factory
/// rieng qua `app = ...` (xem `laravel-rust-macros-0.1.5/src/testing.rs`).
fn small_limit_app() -> laravel::Application {
    app::testing::configure()
        .with_envs([("UPLOAD_MAX_SIZE_MB", "1")])
        .create()
}

#[laravel::test(app = small_limit_app)]
async fn upload_over_configured_limit_returns_413(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let admin = make_admin().await?;
    let root = make_root().await?;

    // File 2 MiB vuot limit 1 MiB (nhung duoi 16 MiB mac dinh cu) -> 413.
    // Test client khong gan `Accept` mac dinh nen phai gan tay de loi
    // render dang JSON (xem `laravel-rust-0.1.5/src/testing/request.rs`).
    let res = app
        .post("/api/v1/file/upload")
        .acting_as(&admin)
        .header("accept", "application/json")
        .attach("files[]", Attachment::from_data(png_bytes(2 * 1024 * 1024), "lon.png"))
        .form([
            ("folder_id", root.id.to_string()),
            ("type", "image".to_string()),
            ("path", "_".to_string()),
        ])
        .await;
    res.assert_status(413);
    assert_eq!(
        res.json()["message"].as_str(),
        Some("The POST data is too large."),
        "413 phai tra JSON message cua framework"
    );
    disk.assert_missing("files/lon.png").await;

    // Cung app, file nho duoi limit -> 200 (limit khong chan nham).
    let res = app
        .post("/api/v1/file/upload")
        .acting_as(&admin)
        .header("accept", "application/json")
        .attach("files[]", Attachment::fake_image("dot.png", 1, 1))
        .form([
            ("folder_id", root.id.to_string()),
            ("type", "image".to_string()),
            ("path", "_".to_string()),
        ])
        .await;
    res.assert_ok();
    disk.assert_exists("files/dot.png").await;
    Ok(())
}

#[laravel::test]
async fn upload_20mib_succeeds_with_default_limit(app: Application) -> laravel::Result<()> {
    // App mac dinh (khong override env) -> limit 100 MiB: file 20 MiB
    // vuot moc cu 16 MiB phai 200 (ke-hoach-body-accept §6.2).
    let disk = storage::fake("local")?;
    let admin = make_admin().await?;
    let root = make_root().await?;
    let res = app
        .post("/api/v1/file/upload")
        .acting_as(&admin)
        .attach(
            "files[]",
            Attachment::from_data(png_bytes(20 * 1024 * 1024), "lon20.png"),
        )
        .form([
            ("folder_id", root.id.to_string()),
            ("type", "image".to_string()),
            ("path", "_".to_string()),
        ])
        .await;
    res.assert_ok();
    disk.assert_exists("files/lon20.png").await;
    let stored = File::query()
        .filter(File::name.eq("lon20.png") & File::folder_id.eq(root.id))
        .first()
        .await?;
    assert!(stored.is_some(), "file 20 MiB phai co trong DB sau upload");
    Ok(())
}

#[laravel::test]
async fn viewing_a_file_on_an_unreachable_s3_disk_returns_503(app: Application) -> laravel::Result<()> {
    use app::models::StorageDisk;
    use app::services::disk_registry::encrypt_secret;
    use app::services::{messages, storage as storage_service};
    use base64::Engine;

    let owner = User::factory().create().await?;
    let root = Folder::factory().root().create().await?;
    // Port 1 refuses connections, like a stopped RustFS/MinIO.
    let secret = serde_json::to_value(encrypt_secret("secret").expect("encrypt"))?;
    let disk = StorageDisk::factory()
        .state(move |disk, _| {
            disk.driver("s3").config(json!({
                "bucket": "laranas",
                "region": "us-east-1",
                "endpoint": "http://127.0.0.1:1",
                "path_style": true,
                "access_key": "test",
                "secret_key_encrypted": secret.clone(),
            }))
        })
        .create()
        .await?;
    File::factory()
        .for_(File::folder, &root)
        .for_(File::user, &owner)
        .on_disk(&disk)
        .with_path("files/unreachable.png")
        .create()
        .await?;

    let encoded = base64::engine::general_purpose::STANDARD.encode("unreachable.png");
    let url = storage_service::temporary_file_url(&encoded, 5)?;
    let path = &url[url.find("/view/").expect("signed /view/ url")..];
    let res = app.get(path).await;
    res.assert_status(503);
    assert_eq!(res.json()["message"], messages::disk_offline());
    Ok(())
}
