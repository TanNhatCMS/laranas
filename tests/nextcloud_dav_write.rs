//! `MKCOL` và `PUT` của WebDAV Nextcloud (docs/spec-nextcloud-compat.md NC-6, NC-7).
//!
//! Mọi đường ghi phải đi qua đúng dịch vụ của LaraNAS nên mỗi test kiểm cả phản hồi lẫn
//! dấu vết phụ (hàng DB, `changes`, nhật ký, phiên bản, phiên upload) như đường web/API.
mod support;

use app::jobs::ThumbnailJob;
use app::models::{File, Folder, UploadSession, User};
use app::services::access_grants;
use app::services::file_versions::FileVersionService;
use app::services::nextcloud::{INSTANCE_ID, app_tokens::AppTokenService};
use app::services::quota::QuotaService;
use base64::Engine as _;
use laravel::http::Method;
use laravel::model::create;
use laravel::queue;
use laravel::storage::{self, Bytes};
use laravel::testing::{TestRequest, prelude::*};
use serde_json::json;

const UA: &str = "Mozilla/5.0 (Android) Nextcloud-android/35.2.0 Alpha 51";
const DAV: &str = "/remote.php/dav";

fn basic(login: &str, password: &str) -> String {
    let credentials = format!("{login}:{password}");
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(credentials)
    )
}

/// Request với method bất kỳ — test client chỉ có sẵn các method HTTP chuẩn.
fn dav(app: &Application, method: &str, uri: impl AsRef<str>) -> TestRequest {
    app.request(Method::from_bytes(method.as_bytes()).expect("HTTP method"), uri)
}

async fn issue(user: &User) -> laravel::Result<String> {
    Ok(AppTokenService::issue(user, UA).await?.password)
}

/// `Authorization: Basic` của một app password mới cho `user`.
async fn auth_of(user: &User) -> laravel::Result<String> {
    Ok(basic(&user.username, &issue(user).await?))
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

fn mkcol(app: &Application, auth: &str, uri: impl AsRef<str>) -> TestRequest {
    dav(app, "MKCOL", uri).header("authorization", auth)
}

fn put(app: &Application, auth: &str, uri: impl AsRef<str>, body: impl Into<Bytes>) -> TestRequest {
    dav(app, "PUT", uri).header("authorization", auth).body(body)
}

/// `PUT` kèm các header lẻ (`If-Match`, `X-OC-Mtime`, `X-NC-WebDAV-Auto-Mkcol`…).
fn put_with(
    app: &Application,
    auth: &str,
    uri: impl AsRef<str>,
    body: impl Into<Bytes>,
    headers: &[(&str, &str)],
) -> TestRequest {
    let mut request = dav(app, "PUT", uri).header("authorization", auth);
    for (name, value) in headers {
        request = request.header(name, value);
    }
    request.body(body)
}

async fn fresh(file: &File) -> laravel::Result<File> {
    File::find_alive(file.id)
        .await?
        .ok_or_else(|| laravel::Error::msg("file biến mất sau request"))
}

/// Nội dung đang sống của `file`, đọc từ disk mặc định (đã fake).
async fn stored(file: &File) -> laravel::Result<Vec<u8>> {
    let path = file.path.as_deref().expect("file có path");
    Ok(storage::get(path).await?.to_vec())
}

async fn alive_named(folder_id: u64, name: &str) -> laravel::Result<Option<File>> {
    File::query()
        .filter(File::deleted_at.is_null() & File::folder_id.eq(folder_id) & File::name.eq(name))
        .first()
        .await
}

async fn alive_folder_named(parent_id: u64, name: &str) -> laravel::Result<Option<Folder>> {
    Folder::query()
        .filter(Folder::deleted_at.is_null() & Folder::folder_id.eq(parent_id) & Folder::name.eq(name))
        .first()
        .await
}

// ----------------------------------------------------------------- NC-6: MKCOL

#[laravel::test]
async fn mkcol_creates_a_folder_with_the_web_apis_side_effects(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let member = User::factory().create().await?;
    let shared = Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Shared"))
        .authored(&admin)
        .create()
        .await?;
    shared.assign_roles_to_user(&member, "editor").await?;
    let auth = auth_of(&admin).await?;

    mkcol(&app, &auth, format!("{DAV}/files/{}/Docs", admin.username))
        .await
        .assert_status(201);
    let docs = alive_folder_named(home.id, "Docs").await?.expect("folder vừa tạo");

    // Kế thừa vai trò: member editor của `Shared` nhận editor trên `Shared/Sub` như web.
    mkcol(&app, &auth, format!("{DAV}/files/{}/Shared/Sub", admin.username))
        .await
        .assert_status(201);
    let sub = alive_folder_named(shared.id, "Sub").await?.expect("Sub vừa tạo");
    assert_eq!(
        access_grants::folder_relation(member.id, sub.id).await?,
        Some(access_grants::Relation::Editor),
        "member phải kế thừa editor trên thư mục con"
    );

    // Nhật ký và `changes` như `POST /api/v1/folders/create`.
    app.assert_database_has(
        "activity_log",
        json!({
            "description": "created",
            "subject_type": "App\\Models\\Folder",
            "subject_id": docs.id.to_string(),
        }),
    )
    .await;
    app.assert_database_has(
        "changes",
        json!({
            "item_type": "folder",
            "item_id": docs.id,
            "action": "created",
            "parent_folder_id": home.id,
        }),
    )
    .await;
    app.assert_database_has(
        "changes",
        json!({ "item_type": "folder", "item_id": sub.id, "action": "created" }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn mkcol_on_an_existing_name_is_405(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Docs"))
        .create()
        .await?;
    file(&home, &admin, "Report.pdf", 3).await?;
    let auth = auth_of(&admin).await?;

    mkcol(&app, &auth, format!("{DAV}/files/{}/Docs", admin.username))
        .await
        .assert_status(405);
    // File và thư mục dùng chung không gian tên trong DAV.
    mkcol(&app, &auth, format!("{DAV}/files/{}/Report.pdf", admin.username))
        .await
        .assert_status(405);
    assert_eq!(Folder::query().filter(Folder::folder_id.eq(home.id)).count().await?, 1);
    Ok(())
}

#[laravel::test]
async fn mkcol_needs_its_parent_to_exist(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    support::root_folder().await?;
    let auth = auth_of(&admin).await?;

    mkcol(&app, &auth, format!("{DAV}/files/{}/a/b", admin.username))
        .await
        .assert_status(409);
    assert_eq!(Folder::query().filter(Folder::name.eq("a")).count().await?, 0);
    assert_eq!(Folder::query().filter(Folder::name.eq("b")).count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn mkcol_needs_create_permission(app: Application) -> laravel::Result<()> {
    let home = support::root_folder().await?;
    let owner = User::factory().create().await?;
    let shared = Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Shared"))
        .authored(&owner)
        .create()
        .await?;
    let viewer = User::factory().create().await?;
    let editor = User::factory().create().await?;
    shared.assign_roles_to_user(&viewer, "viewer").await?;
    shared.assign_roles_to_user(&editor, "editor").await?;

    // Viewer chỉ đọc: 403, kể cả ở gốc DAV của chính mình.
    let auth = auth_of(&viewer).await?;
    mkcol(&app, &auth, format!("{DAV}/files/{}/Shared/Sub", viewer.username))
        .await
        .assert_forbidden();
    mkcol(&app, &auth, format!("{DAV}/files/{}/New", viewer.username))
        .await
        .assert_forbidden();

    // Editor có `create`: tạo được bên trong folder của mình.
    let auth = auth_of(&editor).await?;
    mkcol(&app, &auth, format!("{DAV}/files/{}/Shared/Sub", editor.username))
        .await
        .assert_status(201);
    Ok(())
}

#[laravel::test]
async fn mkcol_with_a_name_kept_by_the_trash_is_409(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    Folder::factory()
        .child_of(&home)
        .trashed()
        .state(|f, _| f.name("Old"))
        .create()
        .await?;
    let mut item = file(&home, &admin, "Item.txt", 2).await?;
    item.soft_delete().await?;
    let auth = auth_of(&admin).await?;

    // Unique `(folder_id, name)` của bảng `folders` tính cả hàng đã xóa mềm → 409, không 500.
    mkcol(&app, &auth, format!("{DAV}/files/{}/Old", admin.username))
        .await
        .assert_status(409);
    assert!(alive_folder_named(home.id, "Old").await?.is_none());

    // File trong thùng rác nằm ở bảng khác: không giữ tên của một thư mục mới.
    mkcol(&app, &auth, format!("{DAV}/files/{}/Item.txt", admin.username))
        .await
        .assert_status(201);
    Ok(())
}

// ----------------------------------------------------------------- NC-7: PUT — tạo mới

#[laravel::test]
async fn put_creates_a_file_with_the_upload_side_effects(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let _queue = queue::fake();
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let notes = Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("notes"))
        .create()
        .await?;
    let auth = auth_of(&admin).await?;
    let body = b"hello dav world".to_vec();

    let res = put(
        &app,
        &auth,
        format!("{DAV}/files/{}/notes/todo.txt", admin.username),
        body.clone(),
    )
    .await;
    res.assert_status(201);
    let file = alive_named(notes.id, "todo.txt").await?.expect("file vừa tạo");
    let file_id = file.id;
    assert_eq!(file.size, body.len() as i64);
    res.assert_header("etag", &format!("\"{file_id}v{}\"", file.version));
    res.assert_header("oc-etag", &format!("\"{file_id}v{}\"", file.version));
    res.assert_header("oc-fileid", &format!("{file_id:08}{INSTANCE_ID}"));
    res.assert_header("x-nc-permissions", "RGDNVW");
    assert_eq!(stored(&file).await?.as_slice(), body.as_slice());

    // Nội dung đi qua phiên upload: phiên đã hoàn tất, không còn phiên đang chạy.
    let sessions = UploadSession::query()
        .filter(UploadSession::status.eq("in_progress"))
        .count()
        .await?;
    assert_eq!(sessions, 0);
    // Hậu kỳ: nhật ký, `changes`; file txt không xếp thumbnail.
    app.assert_database_has(
        "activity_log",
        json!({
            "description": "created",
            "subject_type": "App\\Models\\File",
            "subject_id": file.id.to_string(),
        }),
    )
    .await;
    app.assert_database_has(
        "changes",
        json!({
            "item_type": "file",
            "item_id": file.id,
            "action": "created",
            "folder_id": notes.id,
        }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn put_of_an_image_queues_a_thumbnail(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let queue = queue::fake();
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("pics"))
        .create()
        .await?;
    let auth = auth_of(&admin).await?;

    put(
        &app,
        &auth,
        format!("{DAV}/files/{}/pics/dot.png", admin.username),
        b"png-bytes".to_vec(),
    )
    .await
    .assert_status(201);
    queue.assert_pushed_times::<ThumbnailJob>(1);
    Ok(())
}

#[laravel::test]
async fn put_over_an_existing_file_keeps_the_old_content_as_a_version(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let auth = auth_of(&admin).await?;
    let file = file(&home, &admin, "report.txt", 9).await?;
    support::put_content(&file, b"old bytes").await?;
    let before = fresh(&file).await?;

    let res = put(
        &app,
        &auth,
        format!("{DAV}/files/{}/report.txt", admin.username),
        b"new bytes".to_vec(),
    )
    .await;
    res.assert_status(204);
    let after = fresh(&file).await?;
    assert_eq!(after.version, before.version + 1);
    assert_eq!(after.size, 9);
    assert_eq!(stored(&after).await?.as_slice(), b"new bytes");

    // Nội dung cũ thành phiên bản đầu tiên.
    let versions = FileVersionService::list(after.id).await?;
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].size, 9);
    let content = FileVersionService::content(after.disk_id, &versions[0])
        .await
        .map_err(|error| laravel::Error::msg(format!("{error:?}")))?;
    assert_eq!(content.as_ref(), b"old bytes");

    app.assert_database_has(
        "changes",
        json!({ "item_type": "file", "item_id": after.id, "action": "updated" }),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({ "description": "updated", "subject_id": after.id.to_string() }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn a_stale_if_match_writes_nothing(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let auth = auth_of(&admin).await?;
    let file = file(&home, &admin, "kept.txt", 3).await?;
    support::put_content(&file, b"old").await?;
    let before = fresh(&file).await?;
    let current = format!("\"{}v{}\"", before.id, before.version);

    // If-Match lệch: 412 và không ghi gì.
    let stale = format!("\"{}v{}\"", before.id, before.version + 7);
    put_with(
        &app,
        &auth,
        format!("{DAV}/files/{}/kept.txt", admin.username),
        b"new".to_vec(),
        &[("If-Match", stale.as_str())],
    )
    .await
    .assert_status(412);
    let after = fresh(&file).await?;
    assert_eq!(after.version, before.version);
    assert_eq!(stored(&after).await?.as_slice(), b"old");
    app.assert_database_count("file_versions", 0).await;

    // If-Match cho file chưa tồn tại: không có biểu diễn nào để khớp → 412.
    put_with(
        &app,
        &auth,
        format!("{DAV}/files/{}/new.txt", admin.username),
        b"x".to_vec(),
        &[("If-Match", "\"anything\"")],
    )
    .await
    .assert_status(412);
    assert!(alive_named(home.id, "new.txt").await?.is_none());

    // If-Match đúng etag hiện tại thì ghi đè được.
    put_with(
        &app,
        &auth,
        format!("{DAV}/files/{}/kept.txt", admin.username),
        b"new".to_vec(),
        &[("If-Match", current.as_str())],
    )
    .await
    .assert_status(204);
    Ok(())
}

#[laravel::test]
async fn put_with_auto_mkcol_creates_the_missing_parents(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let auth = auth_of(&admin).await?;
    let headers = [("X-NC-WebDAV-Auto-Mkcol", "1")];

    let res = put_with(
        &app,
        &auth,
        format!("{DAV}/files/{}/a/b/c.txt", admin.username),
        b"deep".to_vec(),
        &headers,
    )
    .await;
    res.assert_status(201);
    let a = alive_folder_named(home.id, "a").await?.expect("thư mục a");
    let b = alive_folder_named(a.id, "b").await?.expect("thư mục b");
    let file = alive_named(b.id, "c.txt").await?.expect("c.txt");
    assert_eq!(file.size, 4);
    // Thư mục mới mang `changes` để delta-sync của client thấy chúng xuất hiện.
    app.assert_database_has(
        "changes",
        json!({ "item_type": "folder", "item_id": a.id, "action": "created" }),
    )
    .await;
    app.assert_database_has(
        "changes",
        json!({ "item_type": "folder", "item_id": b.id, "action": "created" }),
    )
    .await;

    // Không có header: thiếu cha → 409 và không tạo gì.
    put(
        &app,
        &auth,
        format!("{DAV}/files/{}/x/y/d.txt", admin.username),
        b"deep".to_vec(),
    )
    .await
    .assert_status(409);
    assert_eq!(Folder::query().filter(Folder::name.eq("x")).count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn put_applies_oc_mtime_and_ctime(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let auth = auth_of(&admin).await?;
    let headers = [("X-OC-Mtime", "1000000000"), ("X-OC-Ctime", "100000100")];

    let res = put_with(
        &app,
        &auth,
        format!("{DAV}/files/{}/keep.txt", admin.username),
        b"keep".to_vec(),
        &headers,
    )
    .await;
    res.assert_status(201);
    res.assert_header("x-oc-mtime", "accepted");
    res.assert_header("x-oc-ctime", "accepted");
    let file = alive_named(home.id, "keep.txt").await?.expect("keep.txt");
    assert_eq!(file.updated_at.as_second(), 1_000_000_000);
    assert_eq!(file.created_at.as_second(), 100_000_100);

    // Header sai dạng: 400, không tạo gì.
    put_with(
        &app,
        &auth,
        format!("{DAV}/files/{}/bad.txt", admin.username),
        b"x".to_vec(),
        &[("X-OC-Mtime", "yesterday")],
    )
    .await
    .assert_status(400);
    let count = File::query().filter(File::name.eq("bad.txt")).count().await?;
    assert_eq!(count, 0);
    Ok(())
}

#[laravel::test]
async fn an_empty_body_creates_an_empty_file(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let auth = auth_of(&admin).await?;

    let res = put(
        &app,
        &auth,
        format!("{DAV}/files/{}/empty.txt", admin.username),
        Vec::new(),
    )
    .await;
    res.assert_status(201);
    let created = alive_named(home.id, "empty.txt").await?.expect("empty.txt");
    assert_eq!(created.size, 0);
    assert!(stored(&created).await?.is_empty());
    // File rỗng đi đường riêng: không có phiên upload nào được tạo.
    app.assert_database_empty("upload_sessions").await;

    // Ghi đè file có nội dung bằng thân rỗng: nội dung cũ thành phiên bản.
    let target = file(&home, &admin, "full.txt", 4).await?;
    support::put_content(&target, b"full").await?;
    put(
        &app,
        &auth,
        format!("{DAV}/files/{}/full.txt", admin.username),
        Vec::new(),
    )
    .await
    .assert_status(204);
    let after = fresh(&target).await?;
    assert_eq!(after.size, 0);
    let versions = FileVersionService::list(after.id).await?;
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].size, 4);
    Ok(())
}

#[laravel::test]
async fn a_mismatched_oc_total_length_is_400(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let auth = auth_of(&admin).await?;

    put_with(
        &app,
        &auth,
        format!("{DAV}/files/{}/counted.txt", admin.username),
        b"abc".to_vec(),
        &[("OC-Total-Length", "9")],
    )
    .await
    .assert_status(400);
    assert!(alive_named(home.id, "counted.txt").await?.is_none());
    app.assert_database_empty("upload_sessions").await;

    // Đúng độ dài thì tạo được.
    put_with(
        &app,
        &auth,
        format!("{DAV}/files/{}/counted.txt", admin.username),
        b"abc".to_vec(),
        &[("OC-Total-Length", "3")],
    )
    .await
    .assert_status(201);
    Ok(())
}

// ----------------------------------------------------------------- NC-7: quyền và giới hạn

#[laravel::test]
async fn put_needs_create_and_update_permission(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let home = support::root_folder().await?;
    let owner = User::factory().create().await?;
    let shared = Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Shared"))
        .authored(&owner)
        .create()
        .await?;
    let viewer = User::factory().create().await?;
    let editor = User::factory().create().await?;
    shared.assign_roles_to_user(&viewer, "viewer").await?;
    shared.assign_roles_to_user(&editor, "editor").await?;
    // Ghi đè cần nội dung thật trên disk (`FileVersionService` đọc lại bản cũ thành phiên bản).
    let note = file(&shared, &owner, "note.txt", 2).await?;
    support::put_content(&note, b"hi").await?;

    // Viewer không có `create` lẫn `update`.
    let auth = auth_of(&viewer).await?;
    put(
        &app,
        &auth,
        format!("{DAV}/files/{}/Shared/new.txt", viewer.username),
        b"x".to_vec(),
    )
    .await
    .assert_forbidden();
    put(
        &app,
        &auth,
        format!("{DAV}/files/{}/Shared/note.txt", viewer.username),
        b"x".to_vec(),
    )
    .await
    .assert_forbidden();
    assert!(alive_named(shared.id, "new.txt").await?.is_none());

    // Editor có `create` + `update`: tạo mới và ghi đè được.
    let auth = auth_of(&editor).await?;
    put(
        &app,
        &auth,
        format!("{DAV}/files/{}/Shared/new.txt", editor.username),
        b"x".to_vec(),
    )
    .await
    .assert_status(201);
    put(
        &app,
        &auth,
        format!("{DAV}/files/{}/Shared/note.txt", editor.username),
        b"y".to_vec(),
    )
    .await
    .assert_status(204);
    Ok(())
}

#[laravel::test]
async fn put_without_enough_quota_is_507(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    support::root_folder().await?;
    let auth = auth_of(&admin).await?;
    QuotaService::set_quota(admin.id, 4).await?;

    put(
        &app,
        &auth,
        format!("{DAV}/files/{}/big.bin", admin.username),
        vec![0u8; 10],
    )
    .await
    .assert_status(507);
    let count = File::query().filter(File::name.eq("big.bin")).count().await?;
    assert_eq!(count, 0);
    app.assert_database_empty("upload_sessions").await;
    Ok(())
}

#[laravel::test]
async fn put_over_a_file_larger_than_64_mib_is_413(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let auth = auth_of(&admin).await?;
    // `FileVersionService` đọc nội dung hiện tại vào bộ nhớ với giới hạn 64 MiB, nên file lớn
    // hơn không ghi đè được; hàng test chỉ cần `files.size` vì guard chạy trước khi đọc object.
    let big = file(&home, &admin, "huge.bin", 64 * 1024 * 1024 + 1).await?;

    put(
        &app,
        &auth,
        format!("{DAV}/files/{}/huge.bin", admin.username),
        b"small".to_vec(),
    )
    .await
    .assert_status(413);
    let after = fresh(&big).await?;
    assert_eq!(after.version, big.version);
    app.assert_database_count("file_versions", 0).await;
    Ok(())
}

#[laravel::test]
async fn a_name_kept_by_a_trashed_file_is_409(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let auth = auth_of(&admin).await?;
    let mut trashed = file(&home, &admin, "note.txt", 5).await?;
    trashed.soft_delete().await?;

    // Unique `(folder_id, name)` của bảng `files` tính cả hàng đã xóa mềm → 409, không 500.
    put(
        &app,
        &auth,
        format!("{DAV}/files/{}/note.txt", admin.username),
        b"new".to_vec(),
    )
    .await
    .assert_status(409);
    assert!(alive_named(home.id, "note.txt").await?.is_none());
    let still_trashed = File::query().filter(File::name.eq("note.txt")).count().await?;
    assert_eq!(still_trashed, 1);
    Ok(())
}

#[laravel::test]
async fn put_onto_a_folder_name_is_refused(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Docs"))
        .create()
        .await?;
    let auth = auth_of(&admin).await?;

    put(
        &app,
        &auth,
        format!("{DAV}/files/{}/Docs", admin.username),
        b"x".to_vec(),
    )
    .await
    .assert_status(409);
    Ok(())
}

#[laravel::test]
async fn members_cannot_write_at_the_dav_root(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let home = support::root_folder().await?;
    let owner = User::factory().create().await?;
    let editor = User::factory().create().await?;
    let mine = Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Mine"))
        .authored(&owner)
        .create()
        .await?;
    mine.assign_roles_to_user(&editor, "editor").await?;
    let auth = auth_of(&editor).await?;

    // Gốc của member là danh sách ảo: không tạo được ngay ở đó (không có `CK`).
    put(
        &app,
        &auth,
        format!("{DAV}/files/{}/loose.txt", editor.username),
        b"x".to_vec(),
    )
    .await
    .assert_forbidden();
    mkcol(&app, &auth, format!("{DAV}/files/{}/Loose", editor.username))
        .await
        .assert_forbidden();

    // Bên trong folder được chia sẻ thì ghi được.
    put(
        &app,
        &auth,
        format!("{DAV}/files/{}/Mine/inside.txt", editor.username),
        b"x".to_vec(),
    )
    .await
    .assert_status(201);
    Ok(())
}

#[laravel::test]
async fn a_write_into_a_hidden_folder_is_404_not_409(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let home = support::root_folder().await?;
    Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Secret"))
        .create()
        .await?;
    let member = User::factory().create().await?;
    let auth = auth_of(&member).await?;

    // Folder tồn tại nhưng member không có vai trò: 404, không lộ sự tồn tại.
    put(
        &app,
        &auth,
        format!("{DAV}/files/{}/Secret/x.txt", member.username),
        b"x".to_vec(),
    )
    .await
    .assert_not_found();
    mkcol(&app, &auth, format!("{DAV}/files/{}/Secret/Sub", member.username))
        .await
        .assert_not_found();

    // Đoạn thiếu thật sự: 409.
    put(
        &app,
        &auth,
        format!("{DAV}/files/{}/Missing/x.txt", member.username),
        b"x".to_vec(),
    )
    .await
    .assert_status(409);
    Ok(())
}
