//! Test JWT vong JWT (ke-hoach-jwt §7). Chi test — khong dung code san pham.
//!
//! Luu y:
//! - `sub` la String ("1", khong phai so 1) — xem `.bangiao/thay-doi-jwt.md` §4.1.
//! - 401 o tang guard co body mac dinh framework `{"message":"Unauthenticated."}`
//!   (khong phai envelope) — xem `.bangiao/thay-doi-jwt.md` §4.8; test chi assert status.
//! - Test client moi request bat dau voi cookie jar rong (khong mang session
//!   tu request truoc) nen `.token(...)` khong kem `acting_as` la Bearer thuan.
//! - Secret de ky token gia lay tu `.env` local (test-only, gitignored) luc
//!   chay test — KHONG hardcode, KHONG in ra log.

use app::models::User;
use base64::Engine as _;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;

const ACCESS_TTL_SECS: u64 = 144000 * 60; // 8_640_000
const DAY_SECS: u64 = 86_400;

async fn make_user(username: &str) -> laravel::Result<User> {
    create!(User {
        name: "Test User",
        username: username,
        password: "password",
    })
    .await
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Secret test-only trong `.env` local (Coder da them, gitignored).
/// Chi dung de ky token gia trong test — khong in, khong commit.
fn test_secret() -> String {
    let env =
        std::fs::read_to_string(format!("{}/.env", env!("CARGO_MANIFEST_DIR"))).expect(".env phai ton tai de test JWT");
    env.lines()
        .find_map(|line| line.strip_prefix("JWT_SECRET="))
        .map(|v| v.trim().trim_matches('"').to_string())
        .filter(|v| !v.is_empty())
        .expect("JWT_SECRET phai co trong .env (test-only, local)")
}

fn forge_token(secret: &str, claims: Value) -> String {
    let key = jsonwebtoken::EncodingKey::from_secret(secret.as_bytes()).expect("encoding key");
    jsonwebtoken::encode(
        &jsonwebtoken::Header::new(jsonwebtoken::Algorithm::HS256),
        &claims,
        &key,
    )
    .expect("ky token gia")
}

fn base_claims(user_id: i64, iat: u64, exp: u64) -> Value {
    json!({
        "iss": "laranas",
        "sub": user_id.to_string(),
        "iat": iat,
        "exp": exp,
        "nbf": iat,
        "jti": uuid::Uuid::new_v4().to_string(),
    })
}

/// Giai payload JWT (khong verify chu ky — chi de doc claim; chu ky
/// duoc chung minh bang viec guard chap nhan/tu choi token).
fn decode_payload(token: &str) -> Value {
    let payload = token.split('.').nth(1).expect("token phai co 3 phan");
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .expect("payload base64url");
    serde_json::from_slice(&bytes).expect("payload JSON")
}

async fn login_token(app: &Application, username: &str) -> String {
    let res = app
        .post("/api/auth/login")
        .json(json!({ "username": username, "password": "password" }))
        .await;
    res.assert_ok();
    res.json()["access_token"]
        .as_str()
        .expect("login phai tra access_token")
        .to_string()
}

#[laravel::test]
async fn login_returns_token_with_valid_shape_and_six_claims(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let res = app
        .post("/api/auth/login")
        .json(json!({ "username": "alice", "password": "password" }))
        .await;
    res.assert_ok();
    let body = res.json();
    assert_eq!(body["success"].as_bool(), Some(true));
    assert_eq!(body["token_type"].as_str(), Some("bearer"));
    assert_eq!(body["expires_in"].as_u64(), Some(ACCESS_TTL_SECS));
    assert_eq!(body["data"]["user"]["username"].as_str(), Some("alice"));
    let token = body["access_token"].as_str().expect("access_token la string");
    assert_eq!(token.split('.').count(), 3, "token phai co 3 phan JWT");

    let claims = decode_payload(token);
    assert_eq!(claims["iss"].as_str(), Some("laranas"));
    assert_eq!(claims["sub"].as_str(), Some(user.id.to_string()).as_deref());
    assert_eq!(
        claims["exp"].as_u64().unwrap() - claims["iat"].as_u64().unwrap(),
        ACCESS_TTL_SECS
    );
    assert_eq!(claims["nbf"].as_u64(), claims["iat"].as_u64());
    assert!(claims["jti"].as_str().is_some_and(|j| !j.is_empty()), "jti phai co");
    assert!(
        claims["iat"]
            .as_u64()
            .is_some_and(|iat| iat <= now_secs() && now_secs() - iat < 60)
    );

    // Verify chu ky bang secret that: token that phai decode duoc.
    let key = jsonwebtoken::DecodingKey::from_secret(test_secret().as_bytes()).expect("decoding key");
    let mut validation = jsonwebtoken::Validation::new(jsonwebtoken::Algorithm::HS256);
    validation.set_issuer(&["laranas"]);
    jsonwebtoken::decode::<Value>(token, &key, &validation).expect("chu ky token login phai hop le");
    Ok(())
}

#[laravel::test]
async fn register_returns_token(app: Application) -> laravel::Result<()> {
    let admin = make_user("admin").await?;
    app::services::permissions::assign_role(admin.id, "admin").await?;
    let res = app
        .post("/api/auth/register")
        .acting_as(&admin)
        .json(json!({
            "name": "Carol",
            "username": "carol",
            "password": "password",
            "password_confirmation": "password",
        }))
        .await;
    res.assert_created();
    let body = res.json();
    assert_eq!(body["success"].as_bool(), Some(true));
    assert_eq!(body["token_type"].as_str(), Some("bearer"));
    assert_eq!(body["expires_in"].as_u64(), Some(ACCESS_TTL_SECS));
    assert!(body["access_token"].as_str().is_some_and(|t| t.split('.').count() == 3));
    assert_eq!(body["data"]["user"]["username"].as_str(), Some("carol"));
    Ok(())
}

#[laravel::test]
async fn bearer_authenticates_protected_route_without_session(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let token = login_token(&app, "alice").await;
    // Khong acting_as, khong cookie tu request truoc (jar rong) -> Bearer thuan.
    let profile = app.post("/api/auth/profile").token(&token).json(json!({})).await;
    profile.assert_ok();
    assert_eq!(profile.json()["username"].as_str(), Some("alice"));
    let folders = app.post("/api/auth/my-folder").token(&token).json(json!({})).await;
    folders.assert_ok();
    assert_eq!(folders.json()["success"].as_bool(), Some(true));
    let _ = user;
    Ok(())
}

#[laravel::test]
async fn bearer_takes_precedence_over_session(app: Application) -> laravel::Result<()> {
    let alice = make_user("alice").await?;
    make_user("bob").await?;
    // Session THAT (cookie tu login cua bob) + Bearer cua alice.
    // Dung `with_cookies_from` vi `acting_as` chen preset user va BO QUA
    // guard hoan toan (khong test duoc thu tu uu tien cua guard).
    let bob_login = app
        .post("/api/auth/login")
        .json(json!({ "username": "bob", "password": "password" }))
        .await;
    bob_login.assert_ok();
    let token = login_token(&app, "alice").await;
    let res = app
        .post("/api/auth/profile")
        .with_cookies_from(&bob_login)
        .token(&token)
        .json(json!({}))
        .await;
    res.assert_ok();
    assert_eq!(res.json()["username"].as_str(), Some("alice"));
    let _ = alice;
    Ok(())
}

#[laravel::test]
async fn invalid_bearer_is_rejected_without_session_fallback(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let secret = test_secret();
    let now = now_secs();

    // Session THAT (cookie tu login) + Bearer sai -> van 401 (khong
    // fallback session). Dung `with_cookies_from` vi `acting_as` chen
    // preset user va BO QUA guard hoan toan.
    let login_res = app
        .post("/api/auth/login")
        .json(json!({ "username": "alice", "password": "password" }))
        .await;
    login_res.assert_ok();

    // Token rac + co session hop le -> van 401.
    app.post("/api/auth/profile")
        .with_cookies_from(&login_res)
        .token("khong-phai-token")
        .json(json!({}))
        .await
        .assert_unauthorized();
    // Token ky bang secret sai + co session hop le -> van 401.
    let wrong = forge_token(
        "sai-secret-du-dai-32-ky-tu-xxxxxx",
        base_claims(user.id, now, now + ACCESS_TTL_SECS),
    );
    app.post("/api/auth/profile")
        .with_cookies_from(&login_res)
        .token(&wrong)
        .json(json!({}))
        .await
        .assert_unauthorized();
    // Token dung secret nhung sub la user khong ton tai -> 401.
    let ghost = forge_token(&secret, base_claims(999_999, now, now + ACCESS_TTL_SECS));
    app.post("/api/auth/profile")
        .token(&ghost)
        .json(json!({}))
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn missing_token_is_rejected(app: Application) {
    app.post("/api/auth/profile")
        .json(json!({}))
        .await
        .assert_unauthorized();
}

#[laravel::test]
async fn expired_bearer_is_rejected(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let secret = test_secret();
    let now = now_secs();
    let expired = forge_token(&secret, base_claims(user.id, now - 3600, now - 60));
    app.post("/api/auth/profile")
        .token(&expired)
        .json(json!({}))
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn bearer_missing_claim_or_wrong_issuer_is_rejected(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let secret = test_secret();
    let now = now_secs();

    // Thieu `jti`.
    let mut no_jti = base_claims(user.id, now, now + ACCESS_TTL_SECS);
    no_jti.as_object_mut().unwrap().remove("jti");
    app.post("/api/auth/profile")
        .token(forge_token(&secret, no_jti))
        .json(json!({}))
        .await
        .assert_unauthorized();
    // Thieu `iss`.
    let mut no_iss = base_claims(user.id, now, now + ACCESS_TTL_SECS);
    no_iss.as_object_mut().unwrap().remove("iss");
    app.post("/api/auth/profile")
        .token(forge_token(&secret, no_iss))
        .json(json!({}))
        .await
        .assert_unauthorized();
    // Sai `iss`.
    let mut wrong_iss = base_claims(user.id, now, now + ACCESS_TTL_SECS);
    wrong_iss["iss"] = json!("ung-dung-khac");
    app.post("/api/auth/profile")
        .token(forge_token(&secret, wrong_iss))
        .json(json!({}))
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn bearer_for_deleted_user_is_rejected(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let token = login_token(&app, "alice").await;
    user.delete().await?;
    app.post("/api/auth/profile")
        .token(&token)
        .json(json!({}))
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn refresh_with_valid_token_issues_new_token_and_blacklists_old(app: Application) -> laravel::Result<()> {
    let _user = make_user("alice").await?;
    let old_token = login_token(&app, "alice").await;
    let old_claims = decode_payload(&old_token);

    let res = app.post("/api/auth/refresh").token(&old_token).json(json!({})).await;
    res.assert_ok();
    let body = res.json();
    assert_eq!(body["success"].as_bool(), Some(true));
    assert_eq!(body["token_type"].as_str(), Some("bearer"));
    assert_eq!(body["expires_in"].as_u64(), Some(ACCESS_TTL_SECS));
    let new_token = body["access_token"].as_str().expect("access_token").to_string();
    assert_ne!(new_token, old_token);
    let new_claims = decode_payload(&new_token);
    // Refresh GIU NGUYEN iat goc, doi jti, exp moi >= exp cu.
    assert_eq!(new_claims["iat"], old_claims["iat"]);
    assert_eq!(new_claims["sub"], old_claims["sub"]);
    assert_ne!(new_claims["jti"], old_claims["jti"]);
    assert!(new_claims["exp"].as_u64() >= old_claims["exp"].as_u64());

    // Token moi dung duoc, token cu het dung duoc o ca API lan refresh.
    app.post("/api/auth/my-folder")
        .token(&new_token)
        .json(json!({}))
        .await
        .assert_ok();
    app.post("/api/auth/my-folder")
        .token(&old_token)
        .json(json!({}))
        .await
        .assert_unauthorized();
    app.post("/api/auth/refresh")
        .token(&old_token)
        .json(json!({}))
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn refresh_keeps_original_iat_across_multiple_refreshes(app: Application) -> laravel::Result<()> {
    let _user = make_user("alice").await?;
    let token1 = login_token(&app, "alice").await;
    let iat1 = decode_payload(&token1)["iat"].as_u64().unwrap();
    let res2 = app.post("/api/auth/refresh").token(&token1).json(json!({})).await;
    res2.assert_ok();
    let token2 = res2.json()["access_token"].as_str().unwrap().to_string();
    let res3 = app.post("/api/auth/refresh").token(&token2).json(json!({})).await;
    res3.assert_ok();
    let token3 = res3.json()["access_token"].as_str().unwrap().to_string();
    // iat khong truot qua 2 lan refresh -> cua so 14 ngay khong gian ra.
    assert_eq!(decode_payload(&token3)["iat"].as_u64(), Some(iat1));
    assert_ne!(decode_payload(&token3)["jti"], decode_payload(&token2)["jti"]);
    Ok(())
}

#[laravel::test]
async fn refresh_expired_but_within_window_succeeds(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let secret = test_secret();
    let now = now_secs();
    // Het exp 1 gio truoc nhung iat moi 1 ngay -> trong cua so 14 ngay.
    let expired = forge_token(&secret, base_claims(user.id, now - DAY_SECS, now - 3600));
    let res = app.post("/api/auth/refresh").token(&expired).json(json!({})).await;
    res.assert_ok();
    let body = res.json();
    assert_eq!(body["success"].as_bool(), Some(true));
    let new_token = body["access_token"].as_str().expect("access_token").to_string();
    let new_claims = decode_payload(&new_token);
    assert_eq!(
        new_claims["iat"].as_u64(),
        Some(now - DAY_SECS),
        "refresh giu nguyen iat goc"
    );
    assert_eq!(
        new_claims["exp"].as_u64().unwrap() - now_secs(),
        ACCESS_TTL_SECS,
        "exp moi = now + TTL"
    );
    // Token moi dung duoc ngay.
    app.post("/api/auth/my-folder")
        .token(&new_token)
        .json(json!({}))
        .await
        .assert_ok();
    // Token cu da bi blacklist (refresh xong khong refresh lai duoc).
    app.post("/api/auth/refresh")
        .token(&expired)
        .json(json!({}))
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn refresh_beyond_14_day_window_is_rejected(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let secret = test_secret();
    let now = now_secs();
    // iat 15 ngay truoc -> qua cua so refresh 14 ngay.
    let stale = forge_token(&secret, base_claims(user.id, now - 15 * DAY_SECS, now - 14 * DAY_SECS));
    let res = app.post("/api/auth/refresh").token(&stale).json(json!({})).await;
    res.assert_unauthorized();
    let body = res.json();
    assert_eq!(body["success"].as_bool(), Some(false));
    assert_eq!(
        body["message"].as_str(),
        Some("Phiên đăng nhập đã hết hạn, vui lòng đăng nhập lại."),
        "qua cua so refresh phai tra token_expired()"
    );
    Ok(())
}

#[laravel::test]
async fn refresh_for_deleted_user_is_rejected(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let token = login_token(&app, "alice").await;
    user.delete().await?;
    app.post("/api/auth/refresh")
        .token(&token)
        .json(json!({}))
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn refresh_without_bearer_is_rejected(app: Application) {
    let res = app.post("/api/auth/refresh").json(json!({})).await;
    res.assert_unauthorized();
    assert_eq!(res.json()["success"].as_bool(), Some(false));
}

#[laravel::test]
async fn logout_with_bearer_blacklists_token(app: Application) -> laravel::Result<()> {
    let _user = make_user("alice").await?;
    let token = login_token(&app, "alice").await;
    let res = app.post("/api/auth/logout").token(&token).json(json!({})).await;
    res.assert_ok();
    assert_eq!(res.json()["message"].as_str(), Some("Đăng xuất thành công"));
    // Token sau logout het dung duoc o ca API lan refresh.
    app.post("/api/auth/profile")
        .token(&token)
        .json(json!({}))
        .await
        .assert_unauthorized();
    app.post("/api/auth/refresh")
        .token(&token)
        .json(json!({}))
        .await
        .assert_unauthorized();
    Ok(())
}

/// TIM THAY (ke-hoach-jwt §3.4): logout nam TRONG nhom guard
/// (`src/routes/api.rs`) nen Bearer het `exp` bi guard chan 401 truoc khi
/// handler kip decode khong-validate-exp de blacklist — du handler
/// `logout` da viet dung §3.4 buoc 1. Day la mau thuan noi bo cua ke
/// hoach (§3.4 buoc 1 vs buoc 4; chi refresh duoc goi ra la "bay" tuong
/// tu o §5 buoc 7.1), KHONG phai Coder lam sai — Coder lam dung ca hai
/// phia ke hoach viet. Khong anh huong bao mat: token het han chi con
/// quyen refresh, ma refresh tu blacklist `jti` cu (test
/// `refresh_expired_but_within_window_succeeds` chung minh) nen van
/// thu hoi duoc qua duong refresh -> logout. Reviewer quyet: doi logout
/// ra ngoai guard nhu refresh, hay chap nhan 401. Test nay ghim hanh vi
/// hien tai (401) + duong thu hoi thay the qua refresh.
#[laravel::test]
async fn logout_with_expired_bearer_is_rejected_by_guard(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let secret = test_secret();
    let now = now_secs();
    // Token het exp nhung trong cua so 14 ngay.
    let expired = forge_token(&secret, base_claims(user.id, now - DAY_SECS, now - 3600));
    app.post("/api/auth/logout")
        .token(&expired)
        .json(json!({}))
        .await
        .assert_unauthorized();
    // Duong thu hoi thay the: refresh token het han -> 200, dong thoi
    // blacklist jti cu -> refresh lai bang token cu phai 401.
    let res = app.post("/api/auth/refresh").token(&expired).json(json!({})).await;
    res.assert_ok();
    let new_token = res.json()["access_token"].as_str().unwrap().to_string();
    app.post("/api/auth/refresh")
        .token(&expired)
        .json(json!({}))
        .await
        .assert_unauthorized();
    // Logout bang token moi van 200 nhu thuong.
    app.post("/api/auth/logout")
        .token(&new_token)
        .json(json!({}))
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn bearer_post_without_xsrf_succeeds(app: Application) -> laravel::Result<()> {
    let _user = make_user("alice").await?;
    let token = login_token(&app, "alice").await;
    // Bearer POST khong XSRF, khong Sec-Fetch-Site -> wrapper mien CSRF.
    app.post("/api/auth/my-folder")
        .token(&token)
        .json(json!({}))
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn login_post_without_xsrf_succeeds(app: Application) -> laravel::Result<()> {
    make_user("alice").await?;
    // Login mien CSRF rieng (route `.without_middleware`).
    app.post("/api/auth/login")
        .json(json!({ "username": "alice", "password": "password" }))
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn session_post_without_xsrf_is_rejected_when_cross_site(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    // Gia lap request cross-site: Sec-Fetch-Site khong phai same-origin
    // thi CSRF phai doi token -> 419. (Test client mac dinh danh dau
    // same-origin nen phai set header nay moi kiem duoc duong 419.)
    let res = app
        .post("/api/auth/my-folder")
        .acting_as(&user)
        .header("sec-fetch-site", "cross-site")
        .json(json!({}))
        .await;
    assert_eq!(
        res.status(),
        419,
        "session POST cross-site khong XSRF phai 419, body: {}",
        res.text()
    );
    Ok(())
}
