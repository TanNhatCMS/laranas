//! NC-5 (docs/spec-nextcloud-compat.md): tải xuống qua `GET`/`HEAD
//! /remote.php/dav/files/{user}/{path}` — body đúng nội dung, đủ header mà client
//! Nextcloud Android đọc (`OC-ETag`, `Last-Modified`, `OC-FileId`, `Content-Length`),
//! `HEAD` không có thân, quyền và nhật ký tải xuống.
mod support;

use app::models::{File, Folder, User};
use app::services::activity_log::{ACTION_DOWNLOADED, SUBJECT_TYPE_FILE};
use app::services::nextcloud::{app_tokens::AppTokenService, dav::props};
use app::services::permissions;
use base64::Engine as _;
use laravel::http::Method;
use laravel::model::create;
use laravel::storage;
use laravel::testing::{TestRequest, TestResponse, prelude::*};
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

async fn folder(parent: Option<&Folder>, name: &str) -> laravel::Result<Folder> {
    create!(Folder {
        name: name.to_string(),
        folder_id: parent.map(|parent| parent.id),
    })
    .await
}

/// Folder như tạo qua API: có role `Folder.{id}.*`, `admin` là folder admin.
async fn authored(parent: Option<&Folder>, name: &str, admin: &User) -> laravel::Result<Folder> {
    let folder = folder(parent, name).await?;
    folder.init_authored_folder().await?;
    folder.assign_roles_to_user(admin, "admin").await?;
    Ok(folder)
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

/// Giá trị `d:getetag` đầu tiên của một body multistatus (đã bỏ escape XML).
fn getetag(body: &str) -> String {
    let start = body.find("<d:getetag>").expect("getetag") + "<d:getetag>".len();
    let end = body[start..].find("</d:getetag>").expect("getetag đóng") + start;
    body[start..end]
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

#[laravel::test]
async fn get_streams_the_file_with_the_headers_the_client_needs(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let owner = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    let content = "Nội dung tải xuống\n".as_bytes();
    let stored = stored_file(&documents, &owner, "report.txt", content).await?;
    let auth = auth_of(&owner).await?;
    let uri = format!("{DAV}/files/{}/Documents/report.txt", owner.username);
    let etag = format!("\"{}v{}\"", stored.id, stored.version);

    let res = dav(&app, "GET", &uri).header("authorization", &auth).await;
    res.assert_ok();
    assert_eq!(&res.bytes()[..], content, "body phải là đúng nội dung đã lưu");
    res.assert_header("etag", &etag);
    res.assert_header("oc-etag", &etag);
    res.assert_header("oc-fileid", &stored.id.to_string());
    res.assert_header("last-modified", &props::http_date(Some(stored.updated_at)));
    res.assert_header("content-type", &props::mime_type("report.txt"));
    res.assert_header("content-length", &content.len().to_string());
    let disposition = res.header("content-disposition").expect("content-disposition");
    assert_eq!(disposition, "attachment; filename=\"report.txt\"", "{disposition}");

    // Etag của GET phải trùng `d:getetag` mà PROPFIND trả cho cùng file, nếu không client
    // coi file đã đổi và tải lại vô hạn.
    let listed = propfind(&app, &auth, &uri, "0").await.text();
    assert_eq!(getetag(&listed), etag, "{listed}");

    // Ghi nhật ký tải xuống như `getfile` của API hiện có.
    app.assert_database_has(
        "activity_log",
        json!({
            "description": ACTION_DOWNLOADED,
            "subject_type": SUBJECT_TYPE_FILE,
            "subject_id": stored.id.to_string(),
            "causer_id": owner.id.to_string(),
        }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn head_returns_the_same_headers_without_a_body(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let owner = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    let content = "văn bản\n".as_bytes();
    let stored = stored_file(&documents, &owner, "note.txt", content).await?;
    let auth = auth_of(&owner).await?;
    let etag = format!("\"{}v{}\"", stored.id, stored.version);

    let res = dav(
        &app,
        "HEAD",
        format!("{DAV}/files/{}/Documents/note.txt", owner.username),
    )
    .header("authorization", &auth)
    .await;
    res.assert_ok();
    assert!(res.bytes().is_empty(), "HEAD không được có thân");
    res.assert_header("etag", &etag);
    res.assert_header("oc-etag", &etag);
    res.assert_header("oc-fileid", &stored.id.to_string());
    res.assert_header("last-modified", &props::http_date(Some(stored.updated_at)));
    res.assert_header("content-type", &props::mime_type("note.txt"));
    res.assert_header("content-length", &content.len().to_string());

    // HEAD chỉ là kiểm tra tồn tại (client gọi liên tục khi đồng bộ): không ghi nhật ký.
    app.assert_database_missing(
        "activity_log",
        json!({ "description": ACTION_DOWNLOADED, "subject_id": stored.id.to_string() }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn head_answers_folders_and_the_root_but_get_does_not(app: Application) -> laravel::Result<()> {
    let owner = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    let auth = auth_of(&owner).await?;

    // Client kiểm tra thư mục tồn tại bằng HEAD trước khi upload: phải là 200.
    let res = dav(&app, "HEAD", format!("{DAV}/files/{}/Documents", owner.username))
        .header("authorization", &auth)
        .await;
    res.assert_ok();
    assert!(res.bytes().is_empty());
    let listed = propfind(&app, &auth, format!("{DAV}/files/{}/Documents", owner.username), "0")
        .await
        .text();
    let etag = getetag(&listed);
    res.assert_header("etag", &etag);
    res.assert_header("oc-etag", &etag);
    res.assert_header("oc-fileid", &documents.id.to_string());

    // Gốc của admin là Home; HEAD 200 với etag khớp PROPFIND.
    let res = dav(&app, "HEAD", format!("{DAV}/files/{}/", owner.username))
        .header("authorization", &auth)
        .await;
    res.assert_ok();
    let listed = propfind(&app, &auth, format!("{DAV}/files/{}/", owner.username), "0")
        .await
        .text();
    res.assert_header("etag", &getetag(&listed));

    // GET không tải được thư mục/gốc: 405, mục có thật nhưng method không dùng được.
    dav(&app, "GET", format!("{DAV}/files/{}/Documents", owner.username))
        .header("authorization", &auth)
        .await
        .assert_status(405);
    dav(&app, "GET", format!("{DAV}/files/{}/", owner.username))
        .header("authorization", &auth)
        .await
        .assert_status(405);

    // Member không có vai trò nào: gốc rỗng vẫn trả lời HEAD bằng 200 (client kiểm tra
    // tài khoản bằng HEAD vào gốc ngay sau khi đăng nhập).
    let stranger = User::factory().create().await?;
    let auth = auth_of(&stranger).await?;
    dav(&app, "HEAD", format!("{DAV}/files/{}/", stranger.username))
        .header("authorization", &auth)
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn a_missing_file_or_a_missing_object_is_not_found(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let owner = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    // Hàng DB có nhưng object không hề được ghi lên ổ.
    file(&documents, &owner, "ghost.txt", 5).await?;
    let auth = auth_of(&owner).await?;

    for method in ["GET", "HEAD"] {
        dav(
            &app,
            method,
            format!("{DAV}/files/{}/Documents/ghost.txt", owner.username),
        )
        .header("authorization", &auth)
        .await
        .assert_not_found();
        dav(
            &app,
            method,
            format!("{DAV}/files/{}/Documents/absent.txt", owner.username),
        )
        .header("authorization", &auth)
        .await
        .assert_not_found();
    }
    Ok(())
}

#[laravel::test]
async fn download_follows_the_visibility_rules(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let home = support::root_folder().await?;
    let owner = User::factory().create().await?;
    let mine = authored(Some(&home), "Mine", &owner).await?;
    let content = "tài liệu chung\n".as_bytes();
    stored_file(&mine, &owner, "shared.txt", content).await?;

    // Không có vai trò ở folder: 404, không lộ sự tồn tại.
    let stranger = User::factory().create().await?;
    let auth = auth_of(&stranger).await?;
    for method in ["GET", "HEAD"] {
        dav(
            &app,
            method,
            format!("{DAV}/files/{}/Mine/shared.txt", stranger.username),
        )
        .header("authorization", &auth)
        .await
        .assert_not_found();
    }

    // Viewer thường: đọc được nội dung.
    let viewer = User::factory().create().await?;
    mine.assign_roles_to_user(&viewer, "viewer").await?;
    let auth = auth_of(&viewer).await?;
    let res = dav(&app, "GET", format!("{DAV}/files/{}/Mine/shared.txt", viewer.username))
        .header("authorization", &auth)
        .await;
    res.assert_ok();
    assert_eq!(&res.bytes()[..], content);

    // Có vai trò nhưng không còn quyền `read`: mục vẫn nhìn thấy nên là 403, không phải 404.
    let member = User::factory().create().await?;
    mine.assign_roles_to_user(&member, "editor").await?;
    let editor = permissions::role_id_by_name(&format!("Folder.{}.editor", mine.id))
        .await?
        .expect("role editor của folder");
    permissions::sync_role_permissions(editor, &[]).await?;
    let auth = auth_of(&member).await?;
    for method in ["GET", "HEAD"] {
        dav(&app, method, format!("{DAV}/files/{}/Mine/shared.txt", member.username))
            .header("authorization", &auth)
            .await
            .assert_forbidden();
    }
    Ok(())
}

#[laravel::test]
async fn a_link_file_is_never_downloadable(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let owner = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    create!(File {
        name: Some("trang.png".to_string()),
        path: Some("https://example.com".to_string()),
        file_type: "link".to_string(),
        size: 0,
        folder_id: documents.id,
        user_id: owner.id,
    })
    .await?;
    let auth = auth_of(&owner).await?;

    for method in ["GET", "HEAD"] {
        dav(
            &app,
            method,
            format!("{DAV}/files/{}/Documents/trang.png", owner.username),
        )
        .header("authorization", &auth)
        .await
        .assert_not_found();
    }
    Ok(())
}
