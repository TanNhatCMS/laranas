use laravel::testing::prelude::*;

// (b) `/api/v1/*` khong token phai tra 401 JSON du khong co `Accept`
// (ke-hoach-body-accept §6.3, nhanh B1).
//
// Test client khong gan `Accept` mac dinh
// (`laravel-rust-0.1.5/src/testing/request.rs:165` — chi `Host` +
// `sec-fetch-site`), nen request "khong Accept" dung `.body()` +
// `.header("content-type", ...)` thay vi `.json()` (`.json()` tu gan
// `Accept: application/json`).

/// POST /api/v1/file khong token, khong `Accept` -> 401 JSON, khong redirect.
#[laravel::test]
async fn api_without_accept_returns_401_json(app: Application) -> laravel::Result<()> {
    let res = app
        .post("/api/v1/file")
        .header("content-type", "application/json")
        .body(r#"{"id":1}"#)
        .await;
    res.assert_unauthorized();
    assert!(
        res.header("location").is_none(),
        "401 tren /api/v1/* khong duoc redirect ve /login"
    );
    assert_eq!(
        res.json(),
        json!({ "success": false, "message": "Thông tin đăng nhập không đúng." }),
        "body 401 phai la envelope, giong request co Accept"
    );
    Ok(())
}

/// Cung request voi `Accept: */*` (mac dinh cua curl) -> 401 JSON.
#[laravel::test]
async fn api_with_wildcard_accept_returns_401_json(app: Application) -> laravel::Result<()> {
    let res = app
        .post("/api/v1/file")
        .header("content-type", "application/json")
        .header("accept", "*/*")
        .body(r#"{"id":1}"#)
        .await;
    res.assert_unauthorized();
    assert!(
        res.header("location").is_none(),
        "401 tren /api/v1/* khong duoc redirect ve /login"
    );
    assert_eq!(
        res.json(),
        json!({ "success": false, "message": "Thông tin đăng nhập không đúng." })
    );
    Ok(())
}

/// Hoi quy: voi `Accept: application/json` -> 401 JSON nhu cu.
#[laravel::test]
async fn api_with_json_accept_returns_401_json_as_before(app: Application) -> laravel::Result<()> {
    let res = app.post("/api/v1/file").json(json!({ "id": 1 })).await;
    res.assert_unauthorized();
    assert_eq!(
        res.json(),
        json!({ "success": false, "message": "Thông tin đăng nhập không đúng." })
    );
    Ok(())
}

/// Ba truong hop tren phai tra body giong nhau (nhanh B1: khong doi shape 401).
#[laravel::test]
async fn api_401_body_is_identical_with_or_without_accept(app: Application) -> laravel::Result<()> {
    let no_accept = app
        .post("/api/v1/file")
        .header("content-type", "application/json")
        .body(r#"{"id":1}"#)
        .await;
    let wildcard = app
        .post("/api/v1/file")
        .header("content-type", "application/json")
        .header("accept", "*/*")
        .body(r#"{"id":1}"#)
        .await;
    let with_json = app.post("/api/v1/file").json(json!({ "id": 1 })).await;
    assert_eq!(no_accept.json(), wildcard.json());
    assert_eq!(no_accept.json(), with_json.json());
    Ok(())
}

/// Doi chung: route web thuong khong doi — `GET /` khong session,
/// khong `Accept` -> van redirect 302 ve `/login`.
#[laravel::test]
async fn web_home_without_session_still_redirects_to_login(app: Application) -> laravel::Result<()> {
    let res = app.get("/").await;
    res.assert_redirect_to("/login");
    Ok(())
}

/// Hoi quy vong 401-envelope (ke-hoach-401-envelope §6.1 muc 7): `GET /`
/// khong session nhung xin JSON -> renderer `AuthFailure` chi doi
/// `/api/v1/*` nen route web van tra body mac dinh cua framework
/// `{"message": "Unauthenticated."}`, khong envelope.
#[laravel::test]
async fn web_home_with_json_accept_still_returns_framework_body(app: Application) -> laravel::Result<()> {
    let res = app.get("/").header("accept", "application/json").await;
    res.assert_unauthorized();
    assert_eq!(res.json(), json!({ "message": "Unauthenticated." }));
    Ok(())
}

/// Prefix cu `/api` da chet (ke-hoach-prefix-v1 §6.4, Q3): `POST /api/file`
/// (route trong guard) -> 404, khong redirect. Khong assert body JSON:
// 404 render qua renderer mac dinh cua framework (HTML khi thieu Accept).
#[laravel::test]
async fn old_api_file_route_returns_404(app: Application) -> laravel::Result<()> {
    let res = app
        .post("/api/file")
        .header("content-type", "application/json")
        .body(r#"{"id":1}"#)
        .await;
    assert_eq!(res.status(), 404, "route cu /api/file phai 404, body: {}", res.text());
    assert!(
        res.header("location").is_none(),
        "route cu /api/file khong duoc redirect"
    );
    Ok(())
}

/// Prefix cu `/api` da chet: `POST /api/auth/login` (route public) -> 404,
/// khong redirect — khong con route nao bam `/api`.
#[laravel::test]
async fn old_api_login_route_returns_404(app: Application) -> laravel::Result<()> {
    let res = app
        .post("/api/auth/login")
        .header("content-type", "application/json")
        .body(r#"{"username":"a","password":"b"}"#)
        .await;
    assert_eq!(
        res.status(),
        404,
        "route cu /api/auth/login phai 404, body: {}",
        res.text()
    );
    assert!(
        res.header("location").is_none(),
        "route cu /api/auth/login khong duoc redirect"
    );
    Ok(())
}

/// Kiem chung token mismatch (ke-hoach-prefix-v1 §6.4 muc 3, Q5): `POST /api/v1/file`
/// khong token, khong XSRF, `Sec-Fetch-Site: cross-site`, khong `Accept`
/// -> CSRF chay truoc `ForceJsonAccept` nen Framework tra 403 voi header
/// `X-CSRF-Error: token-mismatch` (luc do `Accept` chua bi ep). Test client
/// mac dinh gui `sec-fetch-site: same-origin` nen phai override header nay
/// (mau: `tests/jwt.rs` `session_post_without_xsrf_is_rejected_when_cross_site`).
#[laravel::test]
async fn api_csrf_cross_site_without_accept_returns_403_token_mismatch(app: Application) -> laravel::Result<()> {
    let res = app
        .post("/api/v1/file")
        .header("sec-fetch-site", "cross-site")
        .header("content-type", "application/json")
        .body(r#"{"id":1}"#)
        .await;
    assert_eq!(res.status(), 403, "CSRF cross-site phai 403, body: {}", res.text());
    assert_eq!(
        res.header("x-csrf-error").unwrap_or_default(),
        "token-mismatch",
        "thieu header X-CSRF-Error"
    );
    let content_type = res.header("content-type").unwrap_or_default().to_string();
    assert!(
        content_type.contains("text/html"),
        "token mismatch khi thieu Accept, Content-Type thuc te: {content_type}, body: {}",
        res.text()
    );
    Ok(())
}
