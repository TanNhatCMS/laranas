//! Phiên bản qua WebDAV (`/remote.php/dav/versions/{fileId}`, docs/spec-nextcloud-compat.md
//! NC-14): liệt kê lịch sử, tải nội dung một phiên bản, khôi phục phiên bản thành nội dung
//! hiện tại — quyền đọc theo file, quyền khôi phục là `update`.
mod support;

use app::models::{File, Folder, User};
use app::services::file_versions::FileVersionService;
use app::services::nextcloud::app_tokens::AppTokenService;
use base64::Engine as _;
use laravel::http::Method;
use laravel::model::create;
use laravel::storage;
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

fn propfind(app: &Application, auth: &str, uri: impl AsRef<str>, depth: &str) -> TestRequest {
    dav(app, "PROPFIND", uri)
        .header("authorization", auth)
        .header("depth", depth)
}

/// Vị trí của `needle` trong thân phản hồi; `usize::MAX` khi không có, để so thứ tự.
fn at(body: &str, needle: &str) -> usize {
    body.find(needle).unwrap_or(usize::MAX)
}

/// File "report.txt" trong `Docs` với ba nội dung: hiện tại "three", lịch sử "two" (v2) và
/// "one" (v1). Trả về (file, docs).
async fn report_with_history(admin: &User) -> laravel::Result<(File, Folder)> {
    let home = support::root_folder().await?;
    // `.authored` tạo role `Folder.{id}.*` — không có nó thì gán viewer/editor vô hiệu.
    let docs = Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Docs"))
        .authored(admin)
        .create()
        .await?;
    let mut file = create!(File {
        name: Some("report.txt".to_string()),
        path: Some("files/report.txt".to_string()),
        file_type: "document".to_string(),
        size: 3,
        folder_id: docs.id,
        user_id: admin.id,
    })
    .await?;
    support::put_content(&file, b"one").await?;
    support::file_version(&file, b"two").await?;
    support::file_version(&file, b"three").await?;
    file = File::find_alive(file.id).await?.expect("file còn sống");
    Ok((file, docs))
}

fn version_uri(file_id: u64, tail: &str) -> String {
    format!("{DAV}/versions/{file_id}/{tail}")
}

#[laravel::test]
async fn versions_list_the_current_file_then_its_history(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let (file, _) = report_with_history(&admin).await?;
    let auth = auth_of(&admin).await?;

    let res = propfind(&app, &auth, version_uri(file.id, ""), "1").await;
    res.assert_status(207)
        .assert_header("content-type", "application/xml; charset=utf-8");
    let body = res.text();
    // Mục gốc (file hiện tại) đứng đầu, rồi các phiên bản mới nhất trước.
    let root_at = at(
        &body,
        &format!("<d:href>http://localhost{DAV}/versions/{}</d:href>", file.id),
    );
    let two_at = at(
        &body,
        &format!("<d:href>http://localhost{DAV}/versions/{}/2</d:href>", file.id),
    );
    let one_at = at(
        &body,
        &format!("<d:href>http://localhost{DAV}/versions/{}/1</d:href>", file.id),
    );
    assert!(root_at < two_at && two_at < one_at, "{body}");
    // Mục gốc mang số liệu của file hiện tại; phiên bản là bản chụp bất biến.
    assert!(body.contains("<d:displayname>report.txt</d:displayname>"), "{body}");
    assert!(body.contains("<d:getcontentlength>5</d:getcontentlength>"), "{body}");
    assert!(
        body.contains("<d:getcontenttype>text/plain</d:getcontenttype>"),
        "{body}"
    );
    assert!(body.contains("<d:displayname>2</d:displayname>"), "{body}");
    assert!(body.contains("<d:displayname>1</d:displayname>"), "{body}");
    assert!(body.contains("<d:getcontentlength>3</d:getcontentlength>"), "{body}");
    assert!(body.contains("<d:getcontentlength>3</d:getcontentlength>"), "{body}");
    assert!(
        body.contains(&format!("<d:getetag>&quot;{}v2&quot;</d:getetag>", file.id)),
        "{body}"
    );
    assert!(body.contains(&format!("<oc:fileid>{}</oc:fileid>", file.id)), "{body}");
    Ok(())
}

#[laravel::test]
async fn a_version_body_downloads_exactly(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let (file, _) = report_with_history(&admin).await?;
    let auth = auth_of(&admin).await?;

    let res = dav(&app, "GET", version_uri(file.id, "1"))
        .header("authorization", &auth)
        .await;
    res.assert_ok();
    assert_eq!(res.bytes().as_ref(), b"one".as_slice());
    res.assert_header("content-length", "3");
    res.assert_header("content-type", "text/plain");
    res.assert_header("etag", &format!("\"{}v1\"", file.id));

    // HEAD: đúng header, thân rỗng.
    let res = dav(&app, "HEAD", version_uri(file.id, "2"))
        .header("authorization", &auth)
        .await;
    res.assert_ok();
    res.assert_header("content-length", "3");
    assert!(res.bytes().is_empty());
    Ok(())
}

#[laravel::test]
async fn restore_moves_a_version_back_into_the_file(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let (file, docs) = report_with_history(&admin).await?;
    let viewer = User::factory().create().await?;
    let editor = User::factory().create().await?;
    docs.assign_roles_to_user(&viewer, "viewer").await?;
    docs.assign_roles_to_user(&editor, "editor").await?;
    let version_before = File::find_alive(file.id).await?.expect("file sống").version;

    // Viewer chỉ đọc: không khôi phục được.
    let auth = auth_of(&viewer).await?;
    dav(&app, "MOVE", version_uri(file.id, "1"))
        .header("authorization", &auth)
        .await
        .assert_forbidden();

    // Editor có `update`: nội dung v1 trở thành hiện tại, bản "three" thành phiên bản mới.
    let auth = auth_of(&editor).await?;
    let res = dav(&app, "MOVE", version_uri(file.id, "1"))
        .header("authorization", &auth)
        .await;
    res.assert_status(201);
    let restored = File::find_alive(file.id).await?.expect("file sống");
    assert_eq!(restored.version, version_before + 1);
    assert_eq!(restored.size, 3);
    let content = storage::get(restored.path.as_deref().expect("file có path")).await?;
    assert_eq!(content.as_ref(), b"one".as_slice());
    let versions = FileVersionService::list(restored.id).await?;
    assert_eq!(
        versions.len(),
        3,
        "bản hiện tại cũ thành phiên bản mới, không mất lịch sử"
    );
    app.assert_database_has(
        "changes",
        json!({ "item_type": "file", "item_id": file.id, "action": "updated" }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn versions_are_hidden_for_users_who_cannot_read_the_file(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let (file, docs) = report_with_history(&admin).await?;
    let viewer = User::factory().create().await?;
    docs.assign_roles_to_user(&viewer, "viewer").await?;

    // Người ngoài: 404, không lộ sự tồn tại; viewer đọc được file nên thấy lịch sử.
    let auth = auth_of(&viewer).await?;
    propfind(&app, &auth, version_uri(file.id, ""), "1")
        .await
        .assert_status(207);
    let stranger = User::factory().create().await?;
    let auth = auth_of(&stranger).await?;
    propfind(&app, &auth, version_uri(file.id, ""), "1")
        .await
        .assert_not_found();
    dav(&app, "GET", version_uri(file.id, "1"))
        .header("authorization", &auth)
        .await
        .assert_not_found();

    // File đã vào thùng rác: không còn lịch sử để đọc.
    let mut trashed = File::find_alive(file.id).await?.expect("file sống");
    trashed.soft_delete().await?;
    let auth = auth_of(&viewer).await?;
    let res = propfind(&app, &auth, version_uri(file.id, ""), "1").await;
    eprintln!("DEBUG status={} body={}", res.status(), res.text());
    res.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn an_unknown_file_or_version_is_404(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let (file, _) = report_with_history(&admin).await?;
    let auth = auth_of(&admin).await?;

    for uri in [
        // `u64::MAX` không thể là id thật (files.id là BIGINT dương): chắc chắn không tồn tại
        // kể cả khi dãy id của DB test đã chạy rất xa.
        version_uri(u64::MAX, ""),
        version_uri(u64::MAX, "1"),
        version_uri(file.id, "99"),
        version_uri(file.id, "not-a-number"),
    ] {
        propfind(&app, &auth, &uri, "1").await.assert_not_found();
        dav(&app, "GET", &uri)
            .header("authorization", &auth)
            .await
            .assert_not_found();
        dav(&app, "MOVE", &uri)
            .header("authorization", &auth)
            .await
            .assert_not_found();
    }
    // Method không hỗ trợ ở địa chỉ hợp lệ là 405.
    dav(&app, "POST", version_uri(file.id, "1"))
        .header("authorization", &auth)
        .await
        .assert_status(405);
    dav(&app, "DELETE", version_uri(file.id, ""))
        .header("authorization", &auth)
        .await
        .assert_status(405);
    Ok(())
}
