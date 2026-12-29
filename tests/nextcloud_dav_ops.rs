//! Thao tác ghi của WebDAV: `DELETE`, `MOVE`, `COPY` và `PROPPATCH` yêu thích
//! (docs/spec-nextcloud-compat.md NC-8…NC-10).
mod support;

use app::models::{File, Folder, User};
use app::services::drive_views::DriveViews;
use app::services::nextcloud::app_tokens::AppTokenService;
use base64::Engine as _;
use laravel::http::Method;
use laravel::model::create;
use laravel::storage;
use laravel::testing::{TestRequest, TestResponse, prelude::*};
use serde_json::json;

const DAV: &str = "/remote.php/dav";

/// Các cặp (loại, id) user đã gắn sao.
async fn starred(user_id: u64) -> laravel::Result<std::collections::HashSet<(String, u64)>> {
    DriveViews::starred_keys(user_id).await
}

fn basic(login: &str, password: &str) -> String {
    let credentials = format!("{login}:{password}");
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(credentials)
    )
}

fn dav(app: &Application, method: &str, uri: impl AsRef<str>) -> TestRequest {
    app.request(Method::from_bytes(method.as_bytes()).expect("HTTP method"), uri)
}

async fn auth_of(user: &User) -> laravel::Result<String> {
    let password = AppTokenService::issue(user, "Nextcloud-android/35.2.0").await?.password;
    Ok(basic(&user.username, &password))
}

async fn folder(parent: Option<&Folder>, name: &str) -> laravel::Result<Folder> {
    create!(Folder {
        name: name.to_string(),
        folder_id: parent.map(|parent| parent.id),
    })
    .await
}

async fn file(parent: &Folder, author: &User, name: &str, size: i64) -> laravel::Result<File> {
    create!(File {
        name: Some(name.to_string()),
        path: Some(format!("files/{name}")),
        file_type: "document".to_string(),
        size,
        folder_id: parent.id,
        user_id: author.id,
    })
    .await
}

/// File có nội dung thật trên ổ local, như file do upload tạo ra.
async fn stored_file(parent: &Folder, author: &User, name: &str, content: &[u8]) -> laravel::Result<File> {
    let stored = file(parent, author, name, content.len() as i64).await?;
    support::put_content(&stored, content).await?;
    Ok(stored)
}

async fn propfind(app: &Application, auth: &str, uri: impl AsRef<str>, depth: &str) -> TestResponse {
    dav(app, "PROPFIND", uri)
        .header("authorization", auth)
        .header("depth", depth)
        .await
}

#[laravel::test]
async fn delete_puts_a_file_into_the_trash(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    let stored = stored_file(&documents, &admin, "a.txt", b"hello").await?;
    let auth = auth_of(&admin).await?;

    dav(
        &app,
        "DELETE",
        format!("{DAV}/files/{}/Documents/a.txt", admin.username),
    )
    .header("authorization", &auth)
    .await
    .assert_status(204);

    let trashed = File::find_with_trashed(stored.id).await?.expect("hàng vẫn còn");
    assert!(trashed.is_trashed(), "file phải vào thùng rác");
    assert_eq!(trashed.version, stored.version + 1, "soft-delete tăng version");
    app.assert_database_has(
        "changes",
        json!({"item_type": "file", "item_id": stored.id, "action": "trashed"}),
    )
    .await;
    // Không còn hiện trong PROPFIND và DELETE lần hai là 404.
    let listed = propfind(&app, &auth, format!("{DAV}/files/{}/Documents/", admin.username), "1")
        .await
        .text();
    assert!(!listed.contains("a.txt"), "{listed}");
    dav(
        &app,
        "DELETE",
        format!("{DAV}/files/{}/Documents/a.txt", admin.username),
    )
    .header("authorization", &auth)
    .await
    .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn delete_a_folder_trashes_the_whole_tree(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    let nested = folder(Some(&documents), "Nested").await?;
    let stored = file(&documents, &admin, "notes.txt", 12).await?;
    let auth = auth_of(&admin).await?;

    dav(&app, "DELETE", format!("{DAV}/files/{}/Documents", admin.username))
        .header("authorization", &auth)
        .await
        .assert_status(204);

    assert!(Folder::find_with_trashed(documents.id).await?.unwrap().is_trashed());
    assert!(Folder::find_with_trashed(nested.id).await?.unwrap().is_trashed());
    assert!(File::find_with_trashed(stored.id).await?.unwrap().is_trashed());
    app.assert_database_has(
        "changes",
        json!({"item_type": "folder", "item_id": documents.id, "action": "trashed"}),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn move_renames_and_moves_files_between_folders(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    let archive = folder(Some(&home), "Archive").await?;
    let stored = file(&documents, &admin, "a.txt", 12).await?;
    let auth = auth_of(&admin).await?;

    let res = dav(&app, "MOVE", format!("{DAV}/files/{}/Documents/a.txt", admin.username))
        .header("authorization", &auth)
        .header(
            "destination",
            format!("http://localhost/remote.php/dav/files/{}/Archive/b.txt", admin.username),
        )
        .await;
    res.assert_status(201);
    res.assert_header("oc-file-id", &stored.id.to_string());
    res.assert_header("etag", &format!("\"{}v{}\"", stored.id, stored.version));

    let moved = File::find_alive(stored.id).await?.expect("file vẫn sống");
    assert_eq!(moved.name.as_deref(), Some("b.txt"));
    assert_eq!(moved.folder_id, archive.id);
    app.assert_database_has(
        "changes",
        json!({"item_type": "file", "item_id": stored.id, "action": "moved"}),
    )
    .await;
    // Đích mới hiện trong Archive; tên cũ không còn.
    let listed = propfind(&app, &auth, format!("{DAV}/files/{}/Archive/", admin.username), "1")
        .await
        .text();
    assert!(listed.contains("b.txt"), "{listed}");
    propfind(
        &app,
        &auth,
        format!("{DAV}/files/{}/Documents/a.txt", admin.username),
        "0",
    )
    .await
    .assert_not_found();
    // Cha của đích không tồn tại → 409.
    dav(&app, "MOVE", format!("{DAV}/files/{}/Archive/b.txt", admin.username))
        .header("authorization", &auth)
        .header(
            "destination",
            format!("http://localhost/remote.php/dav/files/{}/Missing/c.txt", admin.username),
        )
        .await
        .assert_status(409);
    Ok(())
}

#[laravel::test]
async fn move_with_overwrite_f_keeps_the_destination(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    let archive = folder(Some(&home), "Archive").await?;
    let source = file(&documents, &admin, "a.txt", 12).await?;
    let dest = file(&archive, &admin, "a.txt", 40).await?;
    let auth = auth_of(&admin).await?;

    dav(&app, "MOVE", format!("{DAV}/files/{}/Documents/a.txt", admin.username))
        .header("authorization", &auth)
        .header("overwrite", "F")
        .header(
            "destination",
            format!("http://localhost/remote.php/dav/files/{}/Archive/a.txt", admin.username),
        )
        .await
        .assert_status(412);

    let source = File::find_alive(source.id).await?.expect("nguyên vẹn");
    assert_eq!(source.folder_id, documents.id, "không di chuyển");
    assert!(File::find_alive(dest.id).await?.is_some(), "đích không đổi");
    Ok(())
}

#[laravel::test]
async fn move_onto_an_existing_file_versions_the_old_content(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    let archive = folder(Some(&home), "Archive").await?;
    // Hai tên khác nhau: đường lưu object là `files/{tên}` trên cùng ổ, trùng tên sẽ
    // ghi đè object của nhau trước khi test kịp chạy.
    let source = stored_file(&documents, &admin, "source.txt", b"noi dung moi").await?;
    let dest = stored_file(&archive, &admin, "dest.txt", b"noi dung cu").await?;
    let auth = auth_of(&admin).await?;

    dav(
        &app,
        "MOVE",
        format!("{DAV}/files/{}/Documents/source.txt", admin.username),
    )
    .header("authorization", &auth)
    .header(
        "destination",
        format!(
            "http://localhost/remote.php/dav/files/{}/Archive/dest.txt",
            admin.username
        ),
    )
    .await
    .assert_status(204);

    // Đích giữ id của mình, nội dung là của nguồn, bản cũ thành một phiên bản;
    // nguồn biến mất khỏi DAV (vào thùng rác).
    let replaced = File::find_alive(dest.id).await?.expect("đích vẫn sống");
    assert_eq!(
        &app::services::file_disk::get(replaced.disk_id, replaced.path.as_deref().unwrap_or_default())
            .await
            .expect("object đích")[..],
        b"noi dung moi"
    );
    // Nội dung cũ của đích thành một phiên bản (nội dung nguồn là nội dung hiện tại).
    assert_eq!(
        app::services::file_versions::FileVersionService::list(dest.id)
            .await?
            .len(),
        1
    );
    assert!(File::find_with_trashed(source.id).await?.unwrap().is_trashed());
    Ok(())
}

#[laravel::test]
async fn move_cannot_go_inside_itself(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let outer = folder(Some(&home), "Outer").await?;
    folder(Some(&outer), "Inner").await?;
    let auth = auth_of(&admin).await?;

    dav(&app, "MOVE", format!("{DAV}/files/{}/Outer", admin.username))
        .header("authorization", &auth)
        .header(
            "destination",
            format!(
                "http://localhost/remote.php/dav/files/{}/Outer/Inner/Moved",
                admin.username
            ),
        )
        .await
        .assert_status(409);
    Ok(())
}

#[laravel::test]
async fn copy_makes_a_new_file_with_the_same_content(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    let _archive = folder(Some(&home), "Archive").await?;
    let source = stored_file(&documents, &admin, "a.txt", b"ban sao").await?;
    let auth = auth_of(&admin).await?;

    let res = dav(&app, "COPY", format!("{DAV}/files/{}/Documents/a.txt", admin.username))
        .header("authorization", &auth)
        .header(
            "destination",
            format!(
                "http://localhost/remote.php/dav/files/{}/Archive/copy.txt",
                admin.username
            ),
        )
        .await;
    res.assert_status(201);
    let copy = File::find_alive(
        res.header("oc-file-id")
            .expect("oc-file-id")
            .parse::<u64>()
            .expect("số"),
    )
    .await?
    .expect("file mới");
    assert_ne!(copy.id, source.id);
    assert_eq!(copy.size, source.size);
    assert_eq!(
        &app::services::file_disk::get(copy.disk_id, copy.path.as_deref().unwrap_or_default())
            .await
            .expect("object bản sao")[..],
        b"ban sao"
    );
    // Nguồn giữ nguyên; có dòng `changes` created cho bản sao.
    assert!(File::find_alive(source.id).await?.is_some());
    app.assert_database_has(
        "changes",
        json!({"item_type": "file", "item_id": copy.id, "action": "created"}),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn copy_refuses_folders_and_keeps_existing_destinations(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    let archive = folder(Some(&home), "Archive").await?;
    let dest = file(&archive, &admin, "a.txt", 40).await?;
    let source = file(&documents, &admin, "a.txt", 12).await?;
    let auth = auth_of(&admin).await?;

    // COPY thư mục → 403 (chưa hỗ trợ).
    dav(&app, "COPY", format!("{DAV}/files/{}/Documents", admin.username))
        .header("authorization", &auth)
        .header(
            "destination",
            format!(
                "http://localhost/remote.php/dav/files/{}/Archive/Documents",
                admin.username
            ),
        )
        .await
        .assert_status(403);
    // Overwrite F mà đích đã có → 412, đích nguyên vẹn.
    dav(&app, "COPY", format!("{DAV}/files/{}/Documents/a.txt", admin.username))
        .header("authorization", &auth)
        .header("overwrite", "F")
        .header(
            "destination",
            format!("http://localhost/remote.php/dav/files/{}/Archive/a.txt", admin.username),
        )
        .await
        .assert_status(412);
    assert!(File::find_alive(dest.id).await?.is_some(), "đích không đổi");
    assert!(File::find_alive(source.id).await?.is_some(), "nguồn không đổi");
    Ok(())
}

#[laravel::test]
async fn proppatch_toggles_the_favorite_flag(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    let stored = file(&documents, &admin, "a.txt", 12).await?;
    let auth = auth_of(&admin).await?;
    let uri = format!("{DAV}/files/{}/Documents/a.txt", admin.username);

    // Set `oc:favorite = 1` → thêm sao; property lạ rơi vào propstat 404.
    let body = dav(&app, "PROPPATCH", &uri)
        .header("authorization", &auth)
        .body(r#"<?xml version="1.0"?><d:propertyupdate xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns"><d:set><d:prop><oc:favorite>1</oc:favorite><oc:unknown-prop/></d:prop></d:set></d:propertyupdate>"#)
        .await
        .assert_status(207)
        .text();
    assert!(body.contains("<oc:favorite/>"), "{body}");
    assert!(body.contains("<oc:unknown-prop/>"), "{body}");
    let keys = starred(admin.id).await?;
    assert!(keys.contains(&("file".to_string(), stored.id)), "{keys:?}");

    // Remove → bỏ sao; set 0 cũng là bỏ sao.
    dav(&app, "PROPPATCH", &uri)
        .header("authorization", &auth)
        .body(r#"<?xml version="1.0"?><d:propertyupdate xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns"><d:remove><d:prop><oc:favorite/></d:prop></d:remove></d:propertyupdate>"#)
        .await
        .assert_status(207);
    assert!(!starred(admin.id).await?.contains(&("file".to_string(), stored.id)));
    Ok(())
}

#[laravel::test]
async fn a_member_without_the_right_permission_is_refused(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let member = User::factory().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Docs").await?;
    documents.init_authored_folder().await?;
    documents.assign_roles_to_user(&owner, "admin").await?;
    documents.assign_roles_to_user(&member, "viewer").await?;
    let stored = file(&documents, &owner, "a.txt", 12).await?;
    let auth = auth_of(&member).await?;

    // Viewer đọc được nhưng không có `delete`/`update`/`create`.
    dav(&app, "DELETE", format!("{DAV}/files/{}/Docs/a.txt", member.username))
        .header("authorization", &auth)
        .await
        .assert_status(403);
    dav(&app, "MOVE", format!("{DAV}/files/{}/Docs/a.txt", member.username))
        .header("authorization", &auth)
        .header(
            "destination",
            format!("http://localhost/remote.php/dav/files/{}/Docs/b.txt", member.username),
        )
        .await
        .assert_status(403);
    dav(&app, "COPY", format!("{DAV}/files/{}/Docs/a.txt", member.username))
        .header("authorization", &auth)
        .header(
            "destination",
            format!("http://localhost/remote.php/dav/files/{}/Docs/c.txt", member.username),
        )
        .await
        .assert_status(403);
    assert!(File::find_alive(stored.id).await?.is_some(), "không gì bị thay đổi");
    Ok(())
}
