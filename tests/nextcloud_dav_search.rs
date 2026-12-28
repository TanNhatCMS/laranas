//! NC-11 (docs/spec-nextcloud-compat.md): `SEARCH /remote.php/dav` — DASL `basicsearch`
//! đúng hình dạng mà `NcSearchMethod` của client Android gửi (kèm quirk namespace `oc` =
//! `http://nextcloud.com/ns`): yêu thích, tên bỏ dấu, getlastmodified GT/LT + orderby +
//! limit, image/video theo content type, `d:is-collection`, `oc:fileid EQ`, và chỉ trả mục
//! user đọc được.
mod support;

use app::models::{File, Folder, User};
use app::services::nextcloud::app_tokens::AppTokenService;
use base64::Engine as _;
use laravel::http::Method;
use laravel::model::{create, update};
use laravel::testing::{TestRequest, TestResponse, prelude::*};
use laravel::time::Timestamp;

const DAV: &str = "/remote.php/dav";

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

/// File với tên và loại tường minh (loại quyết định `d:getcontenttype` khi search).
async fn file(parent: &Folder, author: &User, name: &str, file_type: &str) -> laravel::Result<File> {
    create!(File {
        name: Some(name.to_string()),
        path: Some(format!("files/{name}")),
        file_type: file_type.to_string(),
        size: 10,
        folder_id: parent.id,
        user_id: author.id,
    })
    .await
}

/// Body DASL đúng hình dạng `NcSearchMethod`: select một danh sách prop, scope
/// `/files/{user}` depth infinity, where, orderby getlastmodified (descending tùy chọn),
/// limit `d:nresults`. `oc` bị client bind SAI namespace — giữ nguyên để test parser.
fn search_body(user: &User, where_xml: &str, order_desc: bool, limit: Option<u64>) -> String {
    let scope = format!("/files/{}", user.username);
    let orderby = if order_desc {
        "<d:orderby><d:order><d:prop><d:getlastmodified/></d:prop><d:descending/></d:order></d:orderby>"
    } else {
        "<d:orderby><d:order><d:prop><d:getlastmodified/></d:prop></d:order></d:orderby>"
    };
    let limit_clause = limit.map_or_else(String::new, |n| {
        format!("<d:limit><d:nresults>{n}</d:nresults></d:limit>")
    });
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <d:searchrequest xmlns:d=\"DAV:\" xmlns:oc=\"http://nextcloud.com/ns\" xmlns:nc=\"http://nextcloud.org/ns\">\n\
         <d:basicsearch>\n\
         <d:select><d:prop><d:displayname/><d:getcontenttype/><d:resourcetype/><d:getcontentlength/>\
         <d:getlastmodified/><d:getetag/><d:creationdate/><oc:fileid/><oc:id/><oc:favorite/>\
         <oc:permissions/><oc:size/><oc:owner-id/><oc:owner-display-name/><oc:comments-unread/>\
         <nc:has-preview/><nc:is-encrypted/><nc:mount-type/><nc:hidden/><nc:creation_time/>\
         <nc:upload_time/></d:prop></d:select>\n\
         <d:from><d:scope><d:href>{scope}</d:href><d:depth>infinity</d:depth></d:scope></d:from>\n\
         <d:where>{where_xml}</d:where>\n\
         {orderby}\n{limit_clause}\n\
         </d:basicsearch>\n</d:searchrequest>"
    )
}

async fn search(app: &Application, auth: &str, body: String) -> TestResponse {
    dav(app, "SEARCH", DAV)
        .header("authorization", auth)
        .header("content-type", "text/xml")
        .body(body)
        .await
}

/// Vị trí href của một mục trong body multistatus (usize::MAX khi không có, để so thứ tự).
fn href_at(body: &str, user: &User, name: &str) -> usize {
    body.find(&format!(
        "<d:href>http://localhost{DAV}/files/{}/Documents/{name}</d:href>",
        user.username
    ))
    .unwrap_or(usize::MAX)
}

#[laravel::test]
async fn name_search_is_accent_insensitive_and_matches_files_and_folders(app: Application) -> laravel::Result<()> {
    let owner = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    folder(Some(&home), "Photos").await?;
    folder(Some(&home), "Báo Cáo 2026").await?;
    file(&documents, &owner, "Hóa đơn.pdf", "document").await?;
    file(&documents, &owner, "photo.png", "image").await?;
    let auth = auth_of(&owner).await?;

    // "hoa don" không dấu khớp "Hóa đơn" (LIKE %…% do client tự bọc).
    let body = search_body(
        &owner,
        "<d:like><d:prop><d:displayname/></d:prop><d:literal>%hoa don%</d:literal></d:like>",
        false,
        None,
    );
    let res = search(&app, &auth, body).await;
    res.assert_status(207);
    let text = res.text();
    assert!(text.contains("<d:displayname>Hóa đơn.pdf</d:displayname>"), "{text}");
    assert_eq!(text.matches("<d:response>").count(), 1, "{text}");

    // "bao cao" khớp thư mục "Báo Cáo 2026" — tìm kiếm phủ cả file lẫn folder.
    let body = search_body(
        &owner,
        "<d:like><d:prop><d:displayname/></d:prop><d:literal>%bao cao%</d:literal></d:like>",
        false,
        None,
    );
    let text = search(&app, &auth, body).await.text();
    assert!(text.contains("<d:displayname>Báo Cáo 2026</d:displayname>"), "{text}");
    assert!(
        text.contains("<d:resourcetype><d:collection/></d:resourcetype>"),
        "{text}"
    );

    // "photo" khớp cả file `photo.png` lẫn thư mục `Photos`.
    let body = search_body(
        &owner,
        "<d:like><d:prop><d:displayname/></d:prop><d:literal>%photo%</d:literal></d:like>",
        false,
        None,
    );
    let text = search(&app, &auth, body).await.text();
    assert!(text.contains("photo.png"), "{text}");
    assert!(text.contains("<d:displayname>Photos</d:displayname>"), "{text}");
    Ok(())
}

#[laravel::test]
async fn favorite_search_returns_only_starred_readable_items(app: Application) -> laravel::Result<()> {
    let owner = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Docs").await?;
    let starred = file(&documents, &owner, "a.txt", "document").await?;
    file(&documents, &owner, "b.txt", "document").await?;
    support::star(&owner, &starred).await?;
    support::star_folder(&owner, &documents).await?;
    let auth = auth_of(&owner).await?;

    // Client FAVORITE_SEARCH: oc:favorite EQ yes (với namespace oc SAI của client).
    let body = search_body(
        &owner,
        "<d:eq><d:prop><oc:favorite/></d:prop><d:literal>yes</d:literal></d:eq>",
        false,
        None,
    );
    let res = search(&app, &auth, body).await;
    res.assert_status(207);
    let text = res.text();
    assert_eq!(text.matches("<d:response>").count(), 2, "file + folder đã sao: {text}");
    assert_eq!(text.matches("<oc:favorite>1</oc:favorite>").count(), 2, "{text}");
    assert!(text.contains("<d:displayname>a.txt</d:displayname>"), "{text}");
    assert!(text.contains("<d:displayname>Docs</d:displayname>"), "{text}");

    // `filterOutFiles` của client: and(is-collection, eq favorite) → chỉ thư mục đã sao.
    let body = search_body(
        &owner,
        "<d:and><d:is-collection/><d:eq><d:prop><oc:favorite/></d:prop><d:literal>yes</d:literal></d:eq></d:and>",
        false,
        None,
    );
    let text = search(&app, &auth, body).await.text();
    assert_eq!(text.matches("<d:response>").count(), 1, "chỉ thư mục: {text}");
    assert!(text.contains("<d:displayname>Docs</d:displayname>"), "{text}");
    Ok(())
}

#[laravel::test]
async fn recently_modified_sorts_descending_and_respects_limit(app: Application) -> laravel::Result<()> {
    let owner = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    let oldest = file(&documents, &owner, "old.txt", "document").await?;
    let middle = file(&documents, &owner, "mid.txt", "document").await?;
    let newest = file(&documents, &owner, "new.txt", "document").await?;
    // Mốc thời gian tự chứa (cuối 2026): base ≈ 2026-12-23, mỗi file cách nhau 1 ngày.
    let base = 1_798_000_000i64;
    for (file, second) in [(&oldest, base), (&middle, base + 86_400), (&newest, base + 2 * 86_400)] {
        let at = Timestamp::from_second(second).expect("timestamp");
        let mut row = file.clone();
        update!(row { updated_at: at }).await?;
    }
    let mut row = documents.clone();
    let long_ago = Timestamp::from_second(1_700_000_000).expect("timestamp");
    update!(row { updated_at: long_ago }).await?;
    let auth = auth_of(&owner).await?;

    // RECENTLY_MODIFIED: getlastmodified GT một mốc ISO + orderby descending + limit 2.
    let body = search_body(
        &owner,
        "<d:gt><d:prop><d:getlastmodified/></d:prop><d:literal>2026-12-01T00:00:00Z</d:literal></d:gt>",
        true,
        Some(2),
    );
    let res = search(&app, &auth, body).await;
    res.assert_status(207);
    let text = res.text();
    assert_eq!(text.matches("<d:response>").count(), 2, "limit 2: {text}");
    let newest_at = href_at(&text, &owner, "new.txt");
    let mid_at = href_at(&text, &owner, "mid.txt");
    let old_at = href_at(&text, &owner, "old.txt");
    assert!(newest_at < mid_at, "mới nhất trước: {text}");
    assert_eq!(old_at, usize::MAX, "limit 2 phải cắt mục cũ nhất: {text}");

    // orderby không có `d:descending` → tăng dần.
    let body = search_body(
        &owner,
        "<d:gt><d:prop><d:getlastmodified/></d:prop><d:literal>2026-12-01T00:00:00Z</d:literal></d:gt>",
        false,
        None,
    );
    let text = search(&app, &auth, body).await.text();
    assert!(
        href_at(&text, &owner, "old.txt") < href_at(&text, &owner, "mid.txt"),
        "{text}"
    );

    // Client tải thêm trang: `d:and(d:lt <mili giây>, d:gt …)` — chỉ file sửa trước `mid`.
    let cutoff_ms = (base + 86_400) * 1000;
    let body = search_body(
        &owner,
        &format!(
            "<d:and><d:lt><d:prop><d:getlastmodified/></d:prop><d:literal>{cutoff_ms}</d:literal></d:lt>             <d:gt><d:prop><d:getlastmodified/></d:prop><d:literal>2026-12-01T00:00:00Z</d:literal></d:gt></d:and>"
        ),
        false,
        None,
    );
    let text = search(&app, &auth, body).await.text();
    assert!(text.contains("<d:displayname>old.txt</d:displayname>"), "{text}");
    assert_eq!(text.matches("<d:response>").count(), 1, "{text}");
    Ok(())
}

#[laravel::test]
async fn gallery_search_matches_image_and_video_content_types(app: Application) -> laravel::Result<()> {
    let owner = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    file(&documents, &owner, "a.png", "image").await?;
    file(&documents, &owner, "clip.mp4", "video").await?;
    file(&documents, &owner, "doc.pdf", "document").await?;
    file(&documents, &owner, "note.txt", "file").await?;
    let auth = auth_of(&owner).await?;

    // GALLERY_SEARCH: or(like getcontenttype image/%, like getcontenttype video/%).
    let body = search_body(
        &owner,
        "<d:or>\
         <d:like><d:prop><d:getcontenttype/></d:prop><d:literal>image/%</d:literal></d:like>\
         <d:like><d:prop><d:getcontenttype/></d:prop><d:literal>video/%</d:literal></d:like>\
         </d:or>",
        true,
        None,
    );
    let res = search(&app, &auth, body).await;
    res.assert_status(207);
    let text = res.text();
    assert_eq!(text.matches("<d:response>").count(), 2, "{text}");
    assert!(text.contains("<d:displayname>a.png</d:displayname>"), "{text}");
    assert!(text.contains("<d:displayname>clip.mp4</d:displayname>"), "{text}");
    assert!(!text.contains("doc.pdf"), "{text}");

    // `filterOutFiles` bọc thêm is-collection: thư mục không có content type → rỗng.
    let body = search_body(
        &owner,
        "<d:and><d:is-collection/>\
         <d:or>\
         <d:like><d:prop><d:getcontenttype/></d:prop><d:literal>image/%</d:literal></d:like>\
         <d:like><d:prop><d:getcontenttype/></d:prop><d:literal>video/%</d:literal></d:like>\
         </d:or></d:and>",
        true,
        None,
    );
    let text = search(&app, &auth, body).await.text();
    assert_eq!(text.matches("<d:response>").count(), 0, "{text}");
    Ok(())
}

#[laravel::test]
async fn search_only_returns_items_the_user_can_read(app: Application) -> laravel::Result<()> {
    let home = support::root_folder().await?;
    let owner = User::factory().admin().create().await?;
    let mine = folder(Some(&home), "Mine").await?;
    let theirs = folder(Some(&home), "Theirs").await?;
    file(&mine, &owner, "mine.txt", "document").await?;
    let hidden = file(&theirs, &owner, "theirs.txt", "document").await?;
    let member = User::factory().create().await?;
    // Tạo role + permission của folder trước (như đường web) rồi mới gán vai trò: thiếu
    // permission `read` gắn cho vai trò thì member có vai trò cũng không đi vào được.
    mine.init_authored_folder().await?;
    mine.assign_roles_to_user(&member, "editor").await?;
    // Member tự gắn sao một file mình không đọc được: không đọc được thì không tìm thấy.
    support::star(&member, &hidden).await?;
    let member_auth = auth_of(&member).await?;

    let body = search_body(
        &member,
        "<d:like><d:prop><d:displayname/></d:prop><d:literal>%txt%</d:literal></d:like>",
        false,
        None,
    );
    let text = search(&app, &member_auth, body).await.text();
    assert!(text.contains("<d:displayname>mine.txt</d:displayname>"), "{text}");
    assert!(!text.contains("theirs.txt"), "folder không vai trò phải ẩn: {text}");

    // Admin thấy cả hai (scope đổi theo tài khoản đang gọi).
    let owner_auth = auth_of(&owner).await?;
    let owner_body = search_body(
        &owner,
        "<d:like><d:prop><d:displayname/></d:prop><d:literal>%txt%</d:literal></d:like>",
        false,
        None,
    );
    let text = search(&app, &owner_auth, owner_body).await.text();
    assert!(text.contains("mine.txt"), "{text}");
    assert!(text.contains("theirs.txt"), "{text}");
    Ok(())
}

#[laravel::test]
async fn search_supports_is_collection_and_fileid_conditions(app: Application) -> laravel::Result<()> {
    let owner = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    let stored = file(&documents, &owner, "a.txt", "document").await?;
    let auth = auth_of(&owner).await?;

    // ChỉCollection: `d:is-collection` một mình.
    let body = search_body(&owner, "<d:is-collection/>", false, None);
    let text = search(&app, &auth, body).await.text();
    assert!(text.contains("<d:displayname>Documents</d:displayname>"), "{text}");
    assert!(!text.contains("a.txt"), "{text}");

    // FILE_ID_SEARCH của client: oc:fileid EQ id (namespace oc sai của client).
    let body = search_body(
        &owner,
        &format!(
            "<d:eq><d:prop><oc:fileid/></d:prop><d:literal>{}</d:literal></d:eq>",
            stored.id
        ),
        false,
        None,
    );
    let text = search(&app, &auth, body).await.text();
    assert_eq!(text.matches("<d:response>").count(), 1, "{text}");
    assert!(text.contains("<d:displayname>a.txt</d:displayname>"), "{text}");
    Ok(())
}

#[laravel::test]
async fn search_rejects_foreign_scope_and_malformed_body(app: Application) -> laravel::Result<()> {
    let owner = User::factory().admin().create().await?;
    support::root_folder().await?;
    let other = User::factory().create().await?;
    let auth = auth_of(&owner).await?;

    // Scope của tài khoản khác: 403.
    let foreign = search_body(&other, "<d:is-collection/>", false, None);
    search(&app, &auth, foreign).await.assert_forbidden();

    // XML hỏng: 400.
    let malformed = "<d:searchrequest><d:basicsearch>".to_string();
    search(&app, &auth, malformed).await.assert_status(400);

    // Root element sai: 400.
    let wrong_root = "<?xml version=\"1.0\"?><d:propfind xmlns:d=\"DAV:\"/>".to_string();
    search(&app, &auth, wrong_root).await.assert_status(400);
    Ok(())
}
