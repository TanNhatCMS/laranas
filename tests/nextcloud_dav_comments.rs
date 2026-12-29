//! Bình luận qua WebDAV (docs/spec-nextcloud-compat.md NC-17): `/remote.php/dav/comments/files/{fileId}`.
mod support;

use app::models::{File, Folder, User};
use app::services::comments::CommentService;
use app::services::nextcloud::app_tokens::AppTokenService;
use base64::Engine as _;
use laravel::http::Method;
use laravel::model::create;
use laravel::testing::{TestRequest, TestResponse, prelude::*};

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

async fn file(parent: &Folder, author: &User, name: &str) -> laravel::Result<File> {
    create!(File {
        name: Some(name.to_string()),
        path: Some(format!("files/{name}")),
        file_type: "document".to_string(),
        size: 1,
        folder_id: parent.id,
        user_id: author.id,
    })
    .await
}

async fn propfind(app: &Application, auth: &str, uri: impl AsRef<str>) -> TestResponse {
    dav(app, "PROPFIND", uri)
        .header("authorization", auth)
        .header("depth", "1")
        .await
}

#[laravel::test]
async fn comments_are_posted_listed_and_deleted(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let docs = folder(Some(&home), "Docs").await?;
    let stored = file(&docs, &admin, "note.txt").await?;
    let auth = auth_of(&admin).await?;
    let base = format!("{DAV}/comments/files/{}", stored.id);

    // POST JSON đúng dạng app Android gửi.
    let res = dav(&app, "POST", &base)
        .header("authorization", &auth)
        .header("content-type", "application/json")
        .body(format!(
            r#"{{"actorId":"{}","actorType":"users","verb":"comment","message":"Xin chào"}}"#,
            admin.username
        ))
        .await;
    res.assert_status(201);
    res.assert_header_present("location");
    CommentService::post(&admin, &stored, "Bình luận hai")
        .await
        .expect("hai");
    // Bình luận rỗng → 400.
    dav(&app, "POST", &base)
        .header("authorization", &auth)
        .header("content-type", "application/json")
        .body(r#"{"actorId":"x","actorType":"users","verb":"comment","message":"   "}"#)
        .await
        .assert_status(400);

    // PROPFIND depth 1: collection + các bình luận, đủ property oc: của plugin comments.
    let res = propfind(&app, &auth, &base).await;
    res.assert_status(207);
    let body = res.text();
    assert_eq!(body.matches("<d:response>").count(), 3, "{body}");
    assert!(
        body.contains("<d:resourcetype><d:collection/></d:resourcetype>"),
        "{body}"
    );
    assert!(body.contains("<oc:message>Xin chào</oc:message>"), "{body}");
    assert!(body.contains("<oc:message>Bình luận hai</oc:message>"), "{body}");
    assert!(
        body.contains(&format!("<oc:actorId>{}</oc:actorId>", admin.username)),
        "{body}"
    );
    assert!(body.contains("<oc:verb>comment</oc:verb>"), "{body}");
    assert!(body.contains("<oc:creationDateTime>"), "{body}");

    // PROPFIND một bình luận theo id; id lạ → 404.
    let comments = CommentService::list(stored.id).await?;
    let first = comments[0].id;
    let one = propfind(&app, &auth, format!("{base}/{first}")).await;
    one.assert_status(207);
    assert_eq!(one.text().matches("<d:response>").count(), 1, "{}", one.text());
    propfind(&app, &auth, format!("{base}/999999")).await.assert_not_found();

    // Chủ bình luận xóa được; xóa lần nữa → 404.
    dav(&app, "DELETE", format!("{base}/{first}"))
        .header("authorization", &auth)
        .await
        .assert_status(204);
    dav(&app, "DELETE", format!("{base}/{first}"))
        .header("authorization", &auth)
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn read_marker_clears_the_unread_count(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let docs = folder(Some(&home), "Docs").await?;
    let stored = file(&docs, &admin, "note.txt").await?;
    let auth = auth_of(&admin).await?;
    let comments = format!("{DAV}/comments/files/{}", stored.id);
    let file_uri = format!("{DAV}/files/{}/Docs/note.txt", admin.username);

    CommentService::post(&admin, &stored, "một").await.expect("bình luận");
    let body = propfind(&app, &auth, &file_uri).await.text();
    assert!(body.contains("<oc:comments-unread>1</oc:comments-unread>"), "{body}");

    // PROPPATCH oc:readMarker = "" → đánh dấu đã đọc tới hiện tại.
    let res = dav(&app, "PROPPATCH", &comments)
        .header("authorization", &auth)
        .body(r#"<?xml version="1.0"?><d:propertyupdate xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns"><d:set><d:prop><oc:readMarker></oc:readMarker></d:prop></d:set></d:propertyupdate>"#)
        .await;
    res.assert_status(207);
    assert!(
        res.text().contains("<d:status>HTTP/1.1 200 OK</d:status>"),
        "{}",
        res.text()
    );
    let body = propfind(&app, &auth, &file_uri).await.text();
    assert!(body.contains("<oc:comments-unread>0</oc:comments-unread>"), "{body}");

    // Bình luận mới sau mốc đọc lại đếm 1.
    CommentService::post(&admin, &stored, "hai").await.expect("bình luận");
    let body = propfind(&app, &auth, &file_uri).await.text();
    assert!(body.contains("<oc:comments-unread>1</oc:comments-unread>"), "{body}");
    Ok(())
}

#[laravel::test]
async fn comments_of_a_hidden_file_or_other_author_are_not_found(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let member = User::factory().create().await?;
    let home = support::root_folder().await?;
    let docs = folder(Some(&home), "Docs").await?;
    docs.init_authored_folder().await?;
    docs.assign_roles_to_user(&owner, "admin").await?;
    docs.assign_roles_to_user(&member, "viewer").await?;
    let stored = file(&docs, &owner, "note.txt").await?;
    let comments = format!("{DAV}/comments/files/{}", stored.id);

    // Người ngoài không thấy bình luận của file mình không đọc được.
    let stranger = User::factory().create().await?;
    let stranger_auth = auth_of(&stranger).await?;
    propfind(&app, &stranger_auth, &comments).await.assert_not_found();
    dav(&app, "POST", &comments)
        .header("authorization", &stranger_auth)
        .header("content-type", "application/json")
        .body(r#"{"actorId":"x","actorType":"users","verb":"comment","message":"m"}"#)
        .await
        .assert_not_found();

    // Viewer đọc được bình luận nhưng không xóa được của người khác.
    CommentService::post(&owner, &stored, "của chủ")
        .await
        .expect("bình luận");
    let id = CommentService::list(stored.id).await?[0].id;
    let member_auth = auth_of(&member).await?;
    propfind(&app, &member_auth, &comments).await.assert_status(207);
    dav(&app, "DELETE", format!("{comments}/{id}"))
        .header("authorization", &member_auth)
        .await
        .assert_not_found();
    assert_eq!(CommentService::list(stored.id).await?.len(), 1, "bình luận còn nguyên");
    Ok(())
}
