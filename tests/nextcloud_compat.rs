//! Lớp API tương thích Nextcloud (docs/spec-nextcloud-compat.md): hợp đồng của Giai đoạn 1
//! với client Nextcloud Android — đăng nhập, xác thực Basic, OCS và WebDAV.
mod support;

use app::models::{AppToken, File, Folder, LoginFlowToken, User};
use app::services::nextcloud::{app_tokens::AppTokenService, login_flow::LoginFlowService, sha256_hex};
use base64::Engine as _;
use laravel::http::Method;
use laravel::model::create;
use laravel::notification;
use laravel::storage;
use laravel::testing::{TestRequest, TestResponse, prelude::*};
use serde_json::json;

const UA: &str = "Mozilla/5.0 (Android) Nextcloud-android/35.2.0 Alpha 51";
const DAV: &str = "/remote.php/dav";
const FLOW: &str = "/index.php/login/v2";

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

/// Vị trí của `needle` trong thân phản hồi; `usize::MAX` khi không có, để so thứ tự.
fn at(body: &str, needle: &str) -> usize {
    body.find(needle).unwrap_or(usize::MAX)
}

async fn propfind(app: &Application, auth: &str, uri: impl AsRef<str>, depth: &str) -> TestResponse {
    dav(app, "PROPFIND", uri)
        .header("authorization", auth)
        .header("depth", depth)
        .await
}

#[laravel::test]
async fn status_php_is_public_and_never_blocks_the_client(app: Application) -> laravel::Result<()> {
    app.get("/status.php")
        .await
        .assert_ok()
        .assert_header("access-control-allow-origin", "*")
        .assert_json(json!({
            "installed": true,
            "maintenance": false,
            "needsDbUpgrade": false,
            "versionstring": "31.0.0",
            "edition": "",
        }));
    Ok(())
}

#[laravel::test]
async fn every_nextcloud_route_needs_an_app_password(app: Application) -> laravel::Result<()> {
    // Client thăm dò bằng HEAD ẩn danh ngay khi đăng nhập: phải là 401 có thử thách, không 404.
    app.request(Method::HEAD, DAV)
        .await
        .assert_unauthorized()
        .assert_header("www-authenticate", "Basic realm=\"LaraNAS\"");

    let user = User::factory().create().await?;
    for uri in [
        "/ocs/v2.php/cloud/user?format=json".to_string(),
        "/ocs/v2.php/cloud/capabilities?format=json".to_string(),
        format!("{DAV}/files/{}/", user.username),
    ] {
        app.get(&uri).await.assert_unauthorized();
        app.get(&uri)
            .header("authorization", basic(&user.username, "not-a-real-password"))
            .await
            .assert_unauthorized();
    }
    // Header Basic sai dạng (không phải base64) cũng chỉ là 401, không phải 500.
    app.get("/status.php").await.assert_ok();
    app.get("/ocs/v2.php/cloud/user")
        .header("authorization", "Basic !!!not-base64!!!")
        .await
        .assert_unauthorized();
    app.assert_database_empty("app_tokens").await;
    Ok(())
}

#[laravel::test]
async fn basic_auth_opens_the_ocs_endpoints_and_records_the_client(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = auth_of(&user).await?;

    let res = app
        .get("/ocs/v2.php/cloud/user?format=json")
        .header("authorization", &auth)
        .await;
    res.assert_ok().assert_header_missing("www-authenticate");
    res.assert_json(json!({
        "ocs": {
            "meta": { "status": "ok", "statuscode": 200, "message": "OK" },
            "data": { "id": user.username, "enabled": true, "display-name": user.name },
        }
    }));
    // Client coi `quota.quota == 0` là lỗi; LaraNAS luôn có hạn mức (mặc định 15 GiB).
    let quota = &res.json()["ocs"]["data"]["quota"];
    assert_ne!(quota["quota"], json!(0), "{quota}");
    assert_eq!(quota["total"], quota["quota"], "{quota}");
    assert_eq!(
        quota["free"],
        json!(quota["total"].as_i64().unwrap() - quota["used"].as_i64().unwrap()),
        "{quota}"
    );

    app.get("/ocs/v2.php/apps/notifications/api/v2/notifications?format=json")
        .header("authorization", &auth)
        .await
        .assert_ok()
        .assert_json(json!({ "ocs": { "meta": { "status": "ok", "statuscode": 200 }, "data": [] } }));

    app.get("/index.php/avatar/alice/512")
        .header("authorization", &auth)
        .await
        .assert_not_found();
    app.get("/index.php/core/preview?fileId=1")
        .header("authorization", &auth)
        .await
        .assert_not_found();

    app.assert_database_has(
        "app_tokens",
        json!({ "user_id": user.id, "login_name": user.username, "name": UA, "revoked_at": null }),
    )
    .await;
    let token = AppToken::query().first().await?.expect("app token");
    assert_eq!(token.token_hash.len(), 64, "chỉ lưu SHA-256 của app password");
    assert!(token.last_used_at.is_some(), "lần dùng đầu tiên được ghi nhận");
    Ok(())
}

#[laravel::test]
async fn a_disabled_account_cannot_use_its_app_password(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = auth_of(&user).await?;
    let mut disabled = user.clone();
    laravel::model::update!(disabled {
        disabled_at: Some(laravel::now())
    })
    .await?;
    app.get("/ocs/v2.php/cloud/user")
        .header("authorization", &auth)
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn capabilities_carry_every_leaf_the_client_parser_requires(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = auth_of(&user).await?;
    let res = app
        .get("/ocs/v2.php/cloud/capabilities?format=json")
        .header("authorization", &auth)
        .await;
    res.assert_ok().assert_header_present("etag");
    let caps = &res.json()["ocs"]["data"];
    let leaf = |path: &str| caps.pointer(&format!("/capabilities/{path}"));

    assert_eq!(caps["version"]["major"], 31);
    assert_eq!(caps["version"]["minor"], 0);
    assert_eq!(caps["version"]["micro"], 0);
    assert_eq!(caps["version"]["string"], "31.0.0");
    assert_eq!(caps["version"]["edition"], "");
    assert_eq!(leaf("core/pollinterval"), Some(&json!(60)));
    assert_eq!(leaf("files/bigfilechunking"), Some(&json!(true)));
    // Mảnh của client = 3 phần 5 MiB của UploadSessionService.
    assert_eq!(leaf("files/chunked_upload/max_size"), Some(&json!(15 * 1024 * 1024)));
    assert_eq!(leaf("files_sharing/resharing"), Some(&json!(false)));
    // T3.1 xong: chia sẻ qua OCS (NC-16) nên bật api + link công khai.
    assert_eq!(leaf("files_sharing/api_enabled"), Some(&json!(true)));
    assert_eq!(leaf("files_sharing/public/enabled"), Some(&json!(true)));
    assert_eq!(leaf("files_sharing/user/send_mail"), Some(&json!(false)));
    assert_eq!(leaf("files_sharing/federation/outgoing"), Some(&json!(false)));
    assert_eq!(leaf("files_sharing/federation/incoming"), Some(&json!(false)));
    assert!(leaf("theming/name").is_some_and(|value| value.is_string()));
    assert!(leaf("theming/slogan").is_some_and(|value| value.is_string()));
    assert!(leaf("theming/color").is_some_and(|value| value.is_string()));
    assert!(leaf("notifications/ocs-endpoints").is_some_and(|value| value.is_array()));

    // `activity` đã có (NC-20): client mở được tab Hoạt động.
    assert!(leaf("activity/apiv2").is_some_and(|value| value.is_array()));

    // Chưa có thì không quảng bá: client sẽ gọi endpoint không tồn tại.
    for absent in [
        "richdocuments",
        "text",
        "external",
        "groupfolders",
        "assistant",
        "end-to-end-encryption",
        "drop_account",
        "security_guard",
        "downloadlimit",
        "support",
        "fullnextsearch",
    ] {
        assert!(
            leaf(absent).is_none(),
            "capability `{absent}` không được có ở giai đoạn 1"
        );
    }
    // `undelete` và `versioning` bật cùng thùng rác và phiên bản DAV (NC-13, NC-14).
    assert_eq!(leaf("files/undelete"), Some(&json!(true)));
    assert_eq!(leaf("files/versioning"), Some(&json!(true)));

    // Client gửi lại etag: 304 để nó dùng bản đã cache.
    let etag = res.header("etag").expect("etag").to_string();
    app.get("/ocs/v2.php/cloud/capabilities?format=json")
        .header("authorization", &auth)
        .header("if-none-match", etag)
        .await
        .assert_status(304);
    Ok(())
}

#[laravel::test]
async fn wipe_check_is_public_and_revoking_the_app_password_cuts_access(app: Application) -> laravel::Result<()> {
    app.post("/index.php/core/wipe/check?format=json")
        .form([("token", "anything")])
        .await
        .assert_ok()
        .assert_json(json!({ "wipe": false }));
    app.post("/index.php/core/wipe/success").await.assert_ok();

    let user = User::factory().create().await?;
    let auth = auth_of(&user).await?;
    app.delete("/ocs/v2.php/core/apppassword?format=json")
        .header("authorization", &auth)
        .await
        .assert_ok();
    app.get("/ocs/v2.php/cloud/user")
        .header("authorization", &auth)
        .await
        .assert_unauthorized();
    app.request(Method::HEAD, DAV)
        .header("authorization", &auth)
        .await
        .assert_unauthorized();
    assert!(AppToken::query().first().await?.expect("app token").is_revoked());
    Ok(())
}

#[laravel::test]
async fn login_flow_hands_out_one_app_password_after_consent(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let init = app.post(FLOW).header("user-agent", UA).await;
    init.assert_ok();
    let poll_token = init.json()["poll"]["token"].as_str().expect("poll token").to_string();
    let login = init.json()["login"].as_str().expect("login url").to_string();
    assert_eq!(poll_token.len(), 128);
    assert_eq!(
        init.json()["poll"]["endpoint"],
        "http://localhost/index.php/login/v2/poll"
    );
    let login_token = login.rsplit('/').next().expect("login token").to_string();
    assert_eq!(login, format!("http://localhost{FLOW}/flow/{login_token}"));
    app.assert_database_has(
        "login_flow_tokens",
        json!({ "status": "pending", "client_name": UA, "user_id": null }),
    )
    .await;
    // DB chỉ giữ hash của hai token.
    let stored = LoginFlowToken::query().first().await?.expect("flow");
    assert_eq!(stored.poll_token_hash, sha256_hex(&poll_token));
    assert_eq!(stored.login_token_hash, sha256_hex(&login_token));

    // Chưa duyệt: client nhận 404 và tiếp tục poll.
    app.post("/index.php/login/v2/poll")
        .form([("token", poll_token.as_str())])
        .await
        .assert_not_found();
    app.post("/index.php/login/v2/poll")
        .form([("token", "unknown-token")])
        .await
        .assert_not_found();
    app.post("/index.php/login/v2/poll")
        .form([("", ""); 0])
        .await
        .assert_not_found();

    // Trình duyệt chưa đăng nhập: về trang đăng nhập rồi quay lại đúng link.
    let redirect = format!("http%3A%2F%2Flocalhost%2Findex.php%2Flogin%2Fv2%2Fflow%2F{login_token}");
    app.get(&login)
        .await
        .assert_redirect_to(format!("/login?redirect={redirect}"));
    app.get("/login").await.assert_inertia().component("Login");
    let page = app.get(format!("/login?redirect={redirect}")).await;
    // `redirect_target` về dạng path để `Login` không chuyển hướng ra ngoài origin.
    page.assert_inertia()
        .equals("redirect", format!("{FLOW}/flow/{login_token}"));
    for unsafe_redirect in [
        "//evil.example/x",
        "https://evil.example/",
        "/admin/users",
        "/index.php/login/v2/grant",
    ] {
        let page = app.get(format!("/login?redirect={unsafe_redirect}")).await;
        let redirect = page.assert_inertia().prop("redirect").cloned();
        assert!(
            redirect.is_none_or(|value| value.is_null()),
            "redirect `{unsafe_redirect}` phải bị bỏ qua: {}",
            page.text()
        );
    }

    // Đăng nhập rồi: trang đồng ý nêu rõ thiết bị nào đang xin. Cookie session phải
    // đi theo (test client không tự giữ cookie giữa các request).
    let page = app.get(&login).acting_as(&user).await;
    page.assert_ok()
        .assert_view_is("nextcloud.login-flow.grant")
        .assert_see("Nextcloud Android 35.2.0")
        .assert_see(&user.name)
        .assert_see_html(r#"<form method="post" action="/index.php/login/v2/grant">"#)
        .assert_see_html(r#"<form method="post" action="/index.php/login/v2/decline">"#);
    page.assert_session_present("nextcloud_login_flow");

    let granted = app
        .post("/index.php/login/v2/grant")
        .acting_as(&user)
        .with_cookies_from(&page)
        .form([("", ""); 0])
        .await;
    granted.assert_ok().assert_view_is("nextcloud.login-flow.done");
    granted.assert_session_missing("nextcloud_login_flow");

    // Poll trả credentials đúng một lần.
    let polled = app
        .post("/index.php/login/v2/poll")
        .form([("token", poll_token.as_str())])
        .await;
    polled.assert_ok();
    let app_password = polled.json()["appPassword"].as_str().expect("app password").to_string();
    assert_eq!(
        polled.json(),
        json!({ "server": "http://localhost", "loginName": user.username, "appPassword": app_password })
    );
    assert_eq!(app_password.len(), 72);
    assert!(app_password.bytes().all(|byte| byte.is_ascii_alphanumeric()));
    app.post("/index.php/login/v2/poll")
        .form([("token", poll_token.as_str())])
        .await
        .assert_not_found();
    app.assert_database_has("login_flow_tokens", json!({ "status": "consumed", "user_id": user.id }))
        .await;

    // App password mở được API; DB chỉ giữ hash của nó.
    let auth = basic(&user.username, &app_password);
    app.get("/ocs/v2.php/cloud/user")
        .header("authorization", &auth)
        .await
        .assert_ok();
    let token = AppToken::query().first().await?.expect("app token");
    assert_eq!(token.token_hash, sha256_hex(&app_password));
    assert_eq!((token.user_id, token.name.as_str()), (user.id, UA));
    Ok(())
}

#[laravel::test]
async fn a_grant_outside_the_browser_flow_or_twice_is_refused(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    // Chưa mở link luồng trong trình duyệt này: không có gì để duyệt.
    app.post("/index.php/login/v2/grant")
        .acting_as(&user)
        .form([("", ""); 0])
        .await
        .assert_ok()
        .assert_view_is("nextcloud.login-flow.forbidden");
    app.post("/index.php/login/v2/decline")
        .acting_as(&user)
        .form([("", ""); 0])
        .await
        .assert_ok()
        .assert_view_is("nextcloud.login-flow.declined");
    app.assert_database_empty("login_flow_tokens").await;

    let init = app.post(FLOW).await;
    let poll_token = init.json()["poll"]["token"].as_str().expect("poll token").to_string();
    let login = init.json()["login"].as_str().expect("login url").to_string();
    // Khách gởi grant: về trang đăng nhập, không cấp gì.
    app.post("/index.php/login/v2/grant")
        .form([("", ""); 0])
        .await
        .assert_redirect_to("/login");
    // Mở link trong trình duyệt của chính tài khoản đó rồi duyệt: được đúng một lần.
    let page = app.get(login).acting_as(&user).await;
    page.assert_ok();
    app.post("/index.php/login/v2/grant")
        .acting_as(&user)
        .with_cookies_from(&page)
        .form([("", ""); 0])
        .await
        .assert_ok()
        .assert_view_is("nextcloud.login-flow.done");
    app.post("/index.php/login/v2/grant")
        .acting_as(&user)
        .form([("", ""); 0])
        .await
        .assert_ok()
        .assert_view_is("nextcloud.login-flow.forbidden");
    // App password chỉ được cấp khi client poll lần đầu thành công.
    app.assert_database_empty("app_tokens").await;
    app.post("/index.php/login/v2/poll")
        .form([("token", poll_token.as_str())])
        .await
        .assert_ok();
    app.assert_database_count("app_tokens", 1).await;
    Ok(())
}

#[laravel::test]
async fn declining_never_hands_out_credentials(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let init = app.post(FLOW).await;
    let poll_token = init.json()["poll"]["token"].as_str().expect("poll token").to_string();
    let login = init.json()["login"].as_str().expect("login url").to_string();

    let page = app.get(&login).acting_as(&user).await;
    page.assert_ok();
    app.post("/index.php/login/v2/decline")
        .acting_as(&user)
        .with_cookies_from(&page)
        .form([("", ""); 0])
        .await
        .assert_ok()
        .assert_view_is("nextcloud.login-flow.declined");
    app.post("/index.php/login/v2/poll")
        .form([("token", poll_token.as_str())])
        .await
        .assert_not_found();
    app.assert_database_has("login_flow_tokens", json!({ "status": "declined", "user_id": null }))
        .await;
    app.assert_database_empty("app_tokens").await;

    // Đã từ chối thì không mở lại trang đồng ý để duyệt.
    app.get(&login)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_view_is("nextcloud.login-flow.forbidden");
    Ok(())
}

#[laravel::test]
async fn an_expired_or_unknown_flow_link_is_refused(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.get(format!("{FLOW}/flow/unknown-token"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_view_is("nextcloud.login-flow.forbidden");

    // Luồng quá 30 phút: `is_live` sai, dù status vẫn còn `pending`.
    let poll_token = app::services::nextcloud::random_alphanumeric(128)?;
    let stale = LoginFlowToken::factory()
        .state({
            let poll_token = poll_token.clone();
            move |flow, _| {
                flow.poll_token_hash(sha256_hex(&poll_token))
                    .login_token_hash(sha256_hex("stale-login-token"))
                    .created_at(laravel::now() - 31.minutes())
            }
        })
        .create()
        .await?;
    app.get(format!("{FLOW}/flow/stale-login-token"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_view_is("nextcloud.login-flow.forbidden");
    app.post("/index.php/login/v2/poll")
        .form([("token", poll_token.as_str())])
        .await
        .assert_not_found();

    // Job dọn dẹp xóa mọi luồng quá hạn.
    assert_eq!(LoginFlowService::purge_expired(30).await?, 1);
    app.assert_database_missing("login_flow_tokens", json!({ "id": stale.id }))
        .await;
    Ok(())
}

#[laravel::test]
async fn webdav_methods_reach_the_handler_only_under_the_dav_prefix(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = auth_of(&user).await?;
    let propfind = Method::from_bytes(b"PROPFIND").expect("PROPFIND");

    dav(&app, "PROPFIND", DAV)
        .header("authorization", &auth)
        .await
        .assert_status(207);
    dav(&app, "OPTIONS", DAV)
        .header("authorization", &auth)
        .await
        .assert_ok()
        // Thiếu `SEARCH` thì client tắt cả Yêu thích, Gần đây, Ảnh.
        .assert_header_contains("allow", "SEARCH")
        .assert_header_contains("allow", "MKCOL")
        .assert_header("dav", "1, 3, 5");
    dav(&app, "HEAD", DAV).header("authorization", &auth).await.assert_ok();
    dav(&app, "POST", DAV)
        .header("authorization", &auth)
        .await
        .assert_status(405);

    // Ngoài tiền tố DAV, method lạ không được rewrite: vẫn 405 như route cho phép.
    app.request(propfind.clone(), "/status.php").await.assert_status(405);
    app.request(Method::from_bytes(b"MKCOL").expect("MKCOL"), "/status.php")
        .await
        .assert_status(405);
    app.request(propfind.clone(), FLOW).await.assert_status(405);
    app.request(propfind, "/").await.assert_status(405);
    Ok(())
}

#[laravel::test]
async fn the_user_segment_of_the_url_must_match_the_account(app: Application) -> laravel::Result<()> {
    let (alice, bob) = (User::factory().create().await?, User::factory().create().await?);
    support::root_folder().await?;
    let auth = auth_of(&alice).await?;
    propfind(&app, &auth, format!("{DAV}/files/{}/", alice.username), "1")
        .await
        .assert_status(207);
    propfind(&app, &auth, format!("{DAV}/files/{}/", bob.username), "1")
        .await
        .assert_not_found();
    propfind(&app, &auth, format!("{DAV}/files/"), "1")
        .await
        .assert_not_found();
    // Collection chưa có ở giai đoạn 1.
    propfind(&app, &auth, format!("{DAV}/avatars/{}/64", alice.username), "1")
        .await
        .assert_not_found();
    propfind(&app, &auth, format!("{DAV}/principals/users/{}/", alice.username), "1")
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn propfind_lists_the_home_children_for_an_admin(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    let photos = folder(Some(&home), "Photos").await?;
    let notes = file(&documents, &admin, "notes.txt", 12).await?;
    file(&photos, &admin, "cover.png", 4096).await?;
    // File kiểu `link` là lối tắt của web: không hiện trong DAV.
    create!(File {
        name: Some("shortcut.txt".to_string()),
        path: Some("https://example.com".to_string()),
        file_type: "link".to_string(),
        size: 0,
        folder_id: documents.id,
        user_id: admin.id,
    })
    .await?;
    let auth = auth_of(&admin).await?;
    let base = format!("http://localhost{DAV}/files/{}", admin.username);

    // Gốc, depth 1: mục gốc trước, rồi các thư mục con theo id.
    let res = propfind(&app, &auth, format!("{DAV}/files/{}/", admin.username), "1").await;
    res.assert_status(207)
        .assert_header("content-type", "application/xml; charset=utf-8")
        .assert_header("dav", "1, 3, 5");
    let body = res.text();
    assert!(
        body.starts_with("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<d:multistatus"),
        "{body}"
    );
    let root = at(&body, &format!("<d:href>{base}/</d:href>"));
    let documents_at = at(&body, &format!("<d:href>{base}/Documents/</d:href>"));
    let photos_at = at(&body, &format!("<d:href>{base}/Photos/</d:href>"));
    assert!(
        root < documents_at && documents_at < photos_at,
        "mục được yêu cầu phải đứng đầu: {body}"
    );
    assert_eq!(at(&body, "notes.txt"), usize::MAX);
    assert_eq!(body.matches("<d:response>").count(), 3);
    assert!(body.contains("<oc:permissions>GDNVCK</oc:permissions>"), "{body}");
    assert!(body.contains("<oc:fileid>"), "{body}");
    assert!(
        !body.contains("<d:status>HTTP/1.1 404"),
        "allprop không có propstat 404: {body}"
    );

    // Depth 0: chỉ mục được yêu cầu, kể cả khi nó là file.
    for uri in [
        format!("{DAV}/files/{}/Documents", admin.username),
        format!("{DAV}/files/{}/Documents/", admin.username),
    ] {
        let one = propfind(&app, &auth, uri, "0").await.text();
        assert_eq!(one.matches("<d:response>").count(), 1, "{one}");
        assert!(one.contains(&format!("<d:href>{base}/Documents/</d:href>")), "{one}");
    }
    let one = propfind(
        &app,
        &auth,
        format!("{DAV}/files/{}/Documents/notes.txt", admin.username),
        "0",
    )
    .await
    .text();
    assert_eq!(one.matches("<d:response>").count(), 1, "{one}");
    assert!(
        one.contains(&format!("<d:href>{base}/Documents/notes.txt</d:href>")),
        "{one}"
    );
    assert!(one.contains("<d:resourcetype/>"), "{one}");

    // Depth 1 trên một thư mục: thư mục trước, rồi các file.
    let body = propfind(&app, &auth, format!("{DAV}/files/{}/Documents/", admin.username), "1")
        .await
        .text();
    let folder_at = at(&body, &format!("<d:href>{base}/Documents/</d:href>"));
    let file_at = at(&body, &format!("<d:href>{base}/Documents/notes.txt</d:href>"));
    assert!(folder_at < file_at, "{body}");
    assert_eq!(at(&body, "shortcut.txt"), usize::MAX);
    assert!(body.contains(&format!("<d:getetag>&quot;{}v", notes.id)), "{body}");
    assert!(body.contains("<d:getlastmodified>"), "{body}");
    assert!(body.contains("<d:getcontentlength>12</d:getcontentlength>"), "{body}");
    assert!(
        body.contains("<d:getcontenttype>text/plain</d:getcontenttype>"),
        "{body}"
    );
    assert!(
        body.contains(&format!("<oc:id>{:08}laranas</oc:id>", notes.id)),
        "{body}"
    );
    assert!(body.contains(&format!("<oc:fileid>{}</oc:fileid>", notes.id)), "{body}");
    assert!(body.contains("<oc:permissions>RGDNVW</oc:permissions>"), "{body}");
    assert!(body.contains("<oc:favorite>0</oc:favorite>"), "{body}");
    assert!(
        body.contains(&format!("<oc:owner-id>{}</oc:owner-id>", admin.username)),
        "{body}"
    );
    assert!(body.contains("<oc:comments-unread>0</oc:comments-unread>"), "{body}");
    assert!(body.contains("<nc:has-preview>false</nc:has-preview>"), "{body}");
    // Thư mục có số liệu của cả cây: 12 byte của notes.txt.
    let listed = &body[..file_at];
    assert!(listed.contains("<oc:size>12</oc:size>"), "{listed}");
    assert!(
        listed.contains("<d:resourcetype><d:collection/></d:resourcetype>"),
        "{listed}"
    );
    assert!(listed.contains("<oc:permissions>RGDNVCK</oc:permissions>"), "{listed}");

    // Client xin đúng một danh sách property: property lạ rơi vào propstat 404.
    let body = dav(&app, "PROPFIND", format!("{DAV}/files/{}/Documents/", admin.username))
        .header("authorization", &auth)
        .header("content-type", "application/xml; charset=utf-8")
        .body(r#"<d:propfind xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns"><d:prop><d:getetag/><oc:permissions/><x:unknown xmlns:x="urn:example"/></d:prop></d:propfind>"#)
        .await
        .text();
    assert_eq!(body.matches("<d:response>").count(), 2, "{body}");
    assert_eq!(
        body.matches("<d:propstat>").count(),
        4,
        "mỗi response có một 200 và một 404: {body}"
    );
    assert_eq!(
        body.matches(r#"<x:unknown xmlns:x="urn:example"/>"#).count(),
        2,
        "{body}"
    );
    assert_eq!(
        body.matches("<d:status>HTTP/1.1 404 Not Found</d:status>").count(),
        2,
        "{body}"
    );
    assert!(
        !body.contains("<d:getlastmodified>"),
        "property không xin không trả: {body}"
    );
    Ok(())
}

#[laravel::test]
async fn propfind_decodes_percent_encoded_paths_and_builds_matching_hrefs(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let docs = folder(Some(&home), "My Docs 100%").await?;
    file(&docs, &admin, "report 2026.txt", 7).await?;
    let auth = auth_of(&admin).await?;
    let base = format!("http://localhost{DAV}/files/{}", admin.username);

    let body = propfind(
        &app,
        &auth,
        format!("{DAV}/files/{}/My%20Docs%20100%25/", admin.username),
        "1",
    )
    .await
    .text();
    assert!(
        body.contains(&format!("<d:href>{base}/My%20Docs%20100%25/</d:href>")),
        "{body}"
    );
    assert!(body.contains("<d:displayname>My Docs 100%</d:displayname>"), "{body}");
    assert!(
        body.contains(&format!("<d:href>{base}/My%20Docs%20100%25/report%202026.txt</d:href>")),
        "{body}"
    );

    // Không có `/` cuối cũng là thư mục; đoạn mã hóa sai ra 404 dạng XML.
    propfind(
        &app,
        &auth,
        format!("{DAV}/files/{}/My%20Docs%20100%25", admin.username),
        "0",
    )
    .await
    .assert_status(207);
    let missing = propfind(
        &app,
        &auth,
        format!("{DAV}/files/{}/My%20Docs%20100%ZZ/", admin.username),
        "0",
    )
    .await;
    missing.assert_not_found();
    missing.assert_header("content-type", "application/xml; charset=utf-8");
    assert!(
        missing
            .text()
            .contains("<d:error xmlns:d=\"DAV:\" xmlns:s=\"http://sabredav.org/ns\">"),
        "{}",
        missing.text()
    );
    Ok(())
}

#[laravel::test]
async fn a_member_sees_only_the_folders_they_hold_a_role_on(app: Application) -> laravel::Result<()> {
    let home = support::root_folder().await?;
    let owner = User::factory().create().await?;
    let mine = authored(Some(&home), "Mine", &owner).await?;
    let _theirs = authored(Some(&home), "Theirs", &owner).await?;
    let _nested = authored(Some(&mine), "Nested", &owner).await?;
    file(&mine, &owner, "shared.txt", 3).await?;
    let member = User::factory().create().await?;
    mine.assign_roles_to_user(&member, "editor").await?;
    let auth = auth_of(&member).await?;
    let base = format!("http://localhost{DAV}/files/{}", member.username);

    // Gốc của member là các folder có vai trò cao nhất, không phải con của Home.
    let body = propfind(&app, &auth, format!("{DAV}/files/{}/", member.username), "1")
        .await
        .text();
    assert_eq!(body.matches("<d:response>").count(), 2, "{body}");
    assert!(body.contains(&format!("<d:href>{base}/Mine/</d:href>")), "{body}");
    assert_eq!(at(&body, "Theirs"), usize::MAX, "{body}");
    assert_eq!(at(&body, "Nested"), usize::MAX, "{body}");
    assert!(
        body.contains("<oc:permissions>GNVCK</oc:permissions>"),
        "editor: sửa và tạo, không xóa: {body}"
    );
    // Gốc của member không có `CK`: họ không thể tạo ngay ở gốc.
    assert!(body.starts_with(&format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<d:multistatus xmlns:d=\"DAV:\" xmlns:oc=\"http://owncloud.org/ns\" xmlns:nc=\"http://nextcloud.org/ns\">\n<d:response>\n<d:href>{base}/</d:href>")), "{body}");
    assert!(body.contains("<oc:permissions>G</oc:permissions>"), "{body}");

    let body = propfind(&app, &auth, format!("{DAV}/files/{}/Mine/", member.username), "1")
        .await
        .text();
    assert!(
        body.contains(&format!("<d:href>{base}/Mine/Nested/</d:href>")),
        "{body}"
    );
    assert!(
        body.contains(&format!("<d:href>{base}/Mine/shared.txt</d:href>")),
        "{body}"
    );
    assert!(body.contains("<oc:permissions>GNVW</oc:permissions>"), "{body}");
    assert!(
        body.contains(&format!("<oc:owner-id>{}</oc:owner-id>", owner.username)),
        "{body}"
    );

    // Folder không có vai trò: 404, không lộ sự tồn tại.
    propfind(&app, &auth, format!("{DAV}/files/{}/Theirs/", member.username), "1")
        .await
        .assert_not_found();
    propfind(&app, &auth, format!("{DAV}/files/{}/Theirs/", member.username), "0")
        .await
        .assert_not_found();

    // Member không có vai trò nào: gốc rỗng.
    let stranger = User::factory().create().await?;
    let auth = auth_of(&stranger).await?;
    let body = propfind(&app, &auth, format!("{DAV}/files/{}/", stranger.username), "1")
        .await
        .text();
    assert_eq!(body.matches("<d:response>").count(), 1, "{body}");
    Ok(())
}

#[laravel::test]
async fn root_folders_with_the_same_name_get_a_suffix(app: Application) -> laravel::Result<()> {
    // Hai folder "Docs" ở hai cây khác nhau (DB chỉ cấm trùng tên trong cùng một cha):
    // gốc DAV của member hiện cả hai, tên hiển thị thứ hai thêm hậu số.
    let home = support::root_folder().await?;
    let other = support::root_folder().await?;
    let member = User::factory().create().await?;
    let first = authored(Some(&home), "Docs", &member).await?;
    let second = authored(Some(&other), "Docs", &member).await?;
    assert!(first.id < second.id, "folder tạo sau có id lớn hơn");
    let auth = auth_of(&member).await?;
    let base = format!("http://localhost{DAV}/files/{}", member.username);

    let body = propfind(&app, &auth, format!("{DAV}/files/{}/", member.username), "1")
        .await
        .text();
    assert_eq!(body.matches("<d:response>").count(), 3, "{body}");
    assert!(body.contains(&format!("<d:href>{base}/Docs/</d:href>")), "{body}");
    assert!(body.contains("<d:displayname>Docs</d:displayname>"), "{body}");
    assert!(
        body.contains(&format!("<d:href>{base}/Docs%20%282%29/</d:href>")),
        "{body}"
    );
    assert!(body.contains("<d:displayname>Docs (2)</d:displayname>"), "{body}");
    assert_eq!(body.matches("<d:displayname>Docs</d:displayname>").count(), 1, "{body}");
    propfind(
        &app,
        &auth,
        format!("{DAV}/files/{}/Docs%20%282%29/", member.username),
        "0",
    )
    .await
    .assert_status(207);
    propfind(
        &app,
        &auth,
        format!("{DAV}/files/{}/Docs%20%283%29/", member.username),
        "0",
    )
    .await
    .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn a_folder_etag_changes_when_its_content_changes(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let docs = folder(Some(&home), "Docs").await?;
    let auth = auth_of(&admin).await?;
    let uri = format!("{DAV}/files/{}/Docs/", admin.username);

    let etag = |body: String| {
        let marker = "<d:getetag>&quot;";
        let start = body.find(marker).expect("etag") + marker.len();
        body[start..body[start..].find("&quot;").expect("etag end") + start].to_string()
    };
    let before = etag(propfind(&app, &auth, &uri, "0").await.text());
    let created = file(&docs, &admin, "a.txt", 1).await?;
    let after = etag(propfind(&app, &auth, &uri, "0").await.text());
    assert_ne!(before, after, "thêm file phải đổi etag của thư mục");

    // Đổi tên file trong thư mục cũng đổi etag của thư mục.
    let mut renamed = created.clone();
    laravel::model::update!(renamed {
        name: Some("b.txt".to_string()),
        updated_at: laravel::now()
    })
    .await?;
    let renamed = etag(propfind(&app, &auth, &uri, "0").await.text());
    assert_ne!(after, renamed);

    // Etag của file dựa vào `version`; nội dung như cũ thì etag như cũ.
    let body = propfind(&app, &auth, format!("{DAV}/files/{}/Docs/b.txt", admin.username), "0")
        .await
        .text();
    assert_eq!(etag(body), format!("{}v{}", created.id, created.version));
    Ok(())
}

/// PNG 2×2 hợp lệ để sinh thumbnail thật.
fn tiny_png() -> Vec<u8> {
    let img = image::RgbImage::from_pixel(2, 2, image::Rgb([200, 120, 30]));
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("PNG hợp lệ");
    out.into_inner()
}

#[laravel::test]
async fn preview_serves_the_thumbnail_of_a_readable_file(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let auth = auth_of(&admin).await?;
    let visible = crate_file(&home, &admin, "photo.png", &tiny_png()).await?;
    let hidden = crate_file(&home, &admin, "other.txt", b"not an image").await?;

    // Có thumbnail → 200 đúng kiểu PNG; chưa có thumbnail → 404 (`forceIcon=0`).
    app.get(format!(
        "/index.php/core/preview?fileId={}&x=64&y=64&forceIcon=0",
        visible.id
    ))
    .header("authorization", &auth)
    .await
    .assert_ok()
    .assert_header("content-type", "image/png");
    app.get(format!("/index.php/core/preview?fileId={}&forceIcon=0", hidden.id))
        .header("authorization", &auth)
        .await
        .assert_not_found();
    // Mục không tồn tại → 404.
    app.get("/index.php/core/preview?fileId=999999&forceIcon=0")
        .header("authorization", &auth)
        .await
        .assert_not_found();
    Ok(())
}

/// File có nội dung thật trên ổ, kiểu file suy từ đuôi tên, thumbnail đã sinh nếu là ảnh.
async fn crate_file(home: &Folder, owner: &User, name: &str, content: &[u8]) -> laravel::Result<File> {
    let file = create!(File {
        name: Some(name.to_string()),
        path: Some(format!("files/{name}")),
        file_type: app::services::upload_sessions::file_type_for_name(name).to_string(),
        size: content.len() as i64,
        folder_id: home.id,
        user_id: owner.id,
    })
    .await?;
    support::put_content(&file, content).await?;
    app::services::thumbnails::ThumbnailService::generate(file.id).await?;
    Ok(file)
}

#[laravel::test]
async fn unified_search_lists_only_files_the_user_can_read(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let member = User::factory().create().await?;
    let home = support::root_folder().await?;
    let docs = authored(Some(&home), "Docs", &owner).await?;
    let secret = folder(Some(&home), "Secrets").await?;
    let bill = file(&docs, &owner, "Bán hàng.txt", 12).await?;
    file(&secret, &owner, "bán hàng kín.txt", 12).await?;
    docs.assign_roles_to_user(&member, "editor").await?;
    let auth = auth_of(&member).await?;

    // Provider duy nhất là `files`.
    let res = app
        .get("/ocs/v2.php/search/providers")
        .header("authorization", &auth)
        .await;
    res.assert_ok();
    let providers = res.json()["ocs"]["data"].as_array().expect("mảng providers").clone();
    assert_eq!(providers.len(), 1, "{providers:?}");
    assert_eq!(providers[0]["id"], json!("files"));

    // Tìm bỏ dấu ("ban ha" khớp "Bán hàng.txt"), chỉ thấy file trong folder có vai trò.
    let res = app
        .get("/ocs/v2.php/search/providers/files/search?term=ban%20ha")
        .header("authorization", &auth)
        .await;
    res.assert_ok();
    let data = &res.json()["ocs"]["data"];
    assert_eq!(data["name"], json!("Tệp"), "{data}");
    let entries = data["entries"].as_array().expect("entries").clone();
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0]["title"], json!("Bán hàng.txt"));
    assert_eq!(entries[0]["subline"], json!("Docs"));
    assert_eq!(entries[0]["attributes"]["fileId"], json!(bill.id.to_string()));
    assert_eq!(entries[0]["attributes"]["path"], json!("/Docs/Bán hàng.txt"));

    // Term rỗng → không có kết quả.
    let res = app
        .get("/ocs/v2.php/search/providers/files/search?term=")
        .header("authorization", &auth)
        .await;
    res.assert_ok();
    assert_eq!(
        res.json()["ocs"]["data"]["entries"].as_array().expect("entries").len(),
        0
    );
    Ok(())
}

#[laravel::test]
async fn user_status_and_recommendations_are_empty(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = auth_of(&user).await?;

    app.get(format!(
        "/ocs/v2.php/apps/user_status/api/v1/statuses/{}",
        user.username
    ))
    .header("authorization", &auth)
    .await
    .assert_ok()
    .assert_json(json!({
        "ocs": { "meta": { "status": "ok", "statuscode": 200 }, "data": null }
    }));
    app.get("/ocs/v2.php/apps/user_status/api/v1/predefined_statuses")
        .header("authorization", &auth)
        .await
        .assert_ok()
        .assert_json(json!({ "ocs": { "meta": { "status": "ok", "statuscode": 200 }, "data": [] } }));
    app.get("/ocs/v2.php/apps/recommendations/api/v1/recommendations")
        .header("authorization", &auth)
        .await
        .assert_ok()
        .assert_json(json!({ "ocs": { "meta": { "status": "ok", "statuscode": 200 }, "data": [] } }));
    Ok(())
}

#[laravel::test]
async fn notifications_list_and_dismiss_follow_the_nextcloud_contract(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = auth_of(&user).await?;
    notification::to([user.clone()].as_slice())
        .send(app::notifications::DiskLowSpace {
            disk_name: "Main".to_string(),
            free_percent: 4.0,
        })
        .await?;

    // GET base: mỗi hàng inbox một đối tượng notification của Nextcloud.
    let res = app
        .get("/ocs/v2.php/apps/notifications/api/v2/notifications")
        .header("authorization", &auth)
        .await;
    res.assert_ok();
    let entries = res.json()["ocs"]["data"].as_array().expect("entries").clone();
    assert_eq!(entries.len(), 1, "{entries:?}");
    let id = entries[0]["notification_id"].as_u64().expect("notification_id");
    assert_eq!(entries[0]["app"], json!("laranas"));
    assert_eq!(entries[0]["subject"], json!("Ổ đĩa Main sắp đầy"));
    assert_eq!(entries[0]["actions"], json!([]));
    assert_eq!(entries[0]["user"], json!(user.username));

    // GET {id}: đúng thông báo; của người khác → 404.
    app.get(format!("/ocs/v2.php/apps/notifications/api/v2/notifications/{id}"))
        .header("authorization", &auth)
        .await
        .assert_ok();
    let other = User::factory().create().await?;
    app.get(format!("/ocs/v2.php/apps/notifications/api/v2/notifications/{id}"))
        .header("authorization", basic(&other.username, "not-a-password"))
        .await
        .assert_unauthorized();

    // DELETE {id} = đánh dấu đã đọc (hàng còn, `read_at` có giá trị).
    app.delete(format!("/ocs/v2.php/apps/notifications/api/v2/notifications/{id}"))
        .header("authorization", &auth)
        .await
        .assert_ok();
    app.assert_database_missing("notifications", json!({ "id": id, "read_at": null }))
        .await;

    // DELETE base: đọc tất cả.
    notification::to([user.clone()].as_slice())
        .send(app::notifications::DiskLowSpace {
            disk_name: "Main".to_string(),
            free_percent: 3.0,
        })
        .await?;
    app.delete("/ocs/v2.php/apps/notifications/api/v2/notifications")
        .header("authorization", &auth)
        .await
        .assert_ok();
    app.assert_database_missing("notifications", json!({ "user_id": user.id, "read_at": null }))
        .await;
    Ok(())
}

#[laravel::test]
async fn activity_feed_lists_the_user_s_own_actions(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let auth = auth_of(&user).await?;
    app::services::activity_log::ActivityLogService::record_file(&user, "uploaded", 11, None).await;
    app::services::activity_log::ActivityLogService::record_file(&other, "uploaded", 12, None).await;
    app::services::activity_log::ActivityLogService::record_file(&user, "downloaded", 13, None).await;

    let res = app
        .get("/ocs/v2.php/apps/activity/api/v2/activity?format=json")
        .header("authorization", &auth)
        .await;
    res.assert_ok();
    // Chỉ hoạt động của chính user, mới nhất trước; header đánh dấu trang sau.
    let entries = res.json()["ocs"]["data"].as_array().expect("entries").clone();
    assert_eq!(entries.len(), 2, "{entries:?}");
    // Mới nhất trước; `activity_id` là id hàng activity_log, `object_id` là id file.
    assert_eq!(entries[0]["type"], json!("downloaded"));
    assert_eq!(entries[0]["object_id"], json!("13"));
    assert_eq!(entries[0]["user"], json!(user.username));
    assert_eq!(entries[0]["affecteduser"], json!(user.username));
    let first = entries[1]["activity_id"].as_u64().expect("id");
    assert_eq!(entries[1]["object_id"], json!("11"));
    res.assert_header("x-activity-last-given", &first.to_string());

    // `since` = id cũ nhất của trang trước → chỉ phần cũ hơn.
    let res = app
        .get(format!(
            "/ocs/v2.php/apps/activity/api/v2/activity?format=json&since={}",
            entries[0]["activity_id"]
        ))
        .header("authorization", &auth)
        .await;
    res.assert_ok();
    let entries = res.json()["ocs"]["data"].as_array().expect("entries").clone();
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0]["type"], json!("uploaded"));
    assert_eq!(entries[0]["object_id"], json!("11"));
    Ok(())
}

#[laravel::test]
async fn the_consent_page_warns_when_the_request_came_from_another_network(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let init = app.post(FLOW).with_ip([203, 0, 113, 50]).header("user-agent", UA).await;
    init.assert_ok();
    let login = init.json()["login"].as_str().expect("login url").to_string();
    let path = login.strip_prefix("http://localhost").expect("same origin").to_string();

    app.get(&path)
        .with_ip([198, 51, 100, 7])
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_view_is("nextcloud.login-flow.grant")
        .assert_see("Cẩn thận");
    app.get(&path)
        .with_ip([203, 0, 113, 50])
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_dont_see("Cẩn thận");
    Ok(())
}

#[laravel::test]
async fn repeated_wrong_basic_credentials_from_one_network_get_429(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let wrong = basic(&user.username, "not-a-real-password");
    for _ in 0..30 {
        app.get("/ocs/v2.php/cloud/user")
            .with_ip([198, 51, 100, 60])
            .header("authorization", &wrong)
            .await
            .assert_unauthorized();
    }
    app.get("/ocs/v2.php/cloud/user")
        .with_ip([198, 51, 100, 60])
        .header("authorization", &auth_of(&user).await?)
        .await
        .assert_status(429);
    // Another network is not affected.
    app.get("/ocs/v2.php/cloud/user")
        .with_ip([198, 51, 100, 61])
        .header("authorization", &auth_of(&user).await?)
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn unauthorized_bodies_follow_the_compat_format(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let wrong = basic(&user.username, "not-a-real-password");

    let dav_response = dav(&app, "PROPFIND", format!("{DAV}/files/{}/", user.username))
        .header("authorization", &wrong)
        .await;
    dav_response
        .assert_unauthorized()
        .assert_header("www-authenticate", "Basic realm=\"LaraNAS\"")
        .assert_header_contains("content-type", "application/xml");
    assert!(dav_response.text().contains("<d:error"));

    let ocs_response = app
        .get("/ocs/v2.php/cloud/user?format=json")
        .header("authorization", &wrong)
        .await;
    ocs_response
        .assert_unauthorized()
        .assert_header("www-authenticate", "Basic realm=\"LaraNAS\"");
    assert_eq!(ocs_response.json()["ocs"]["meta"]["status"], "failure");
    assert_eq!(ocs_response.json()["ocs"]["meta"]["statuscode"], 401);
    Ok(())
}

#[laravel::test]
async fn a_plain_post_under_the_dav_prefix_is_405_except_for_comments(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = auth_of(&user).await?;
    for uri in [
        format!("{DAV}/files/{}/", user.username),
        format!("{DAV}/uploads/{}/some-key", user.username),
        format!("{DAV}/trashbin/{}/trash", user.username),
    ] {
        app.post(&uri).header("authorization", &auth).await.assert_status(405);
    }
    Ok(())
}
