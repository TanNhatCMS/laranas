//! Test JWT vong 2-token (ke-hoach-2token §7–§8). Chi test — khong dung code san pham.
//!
//! Luu y:
//! - `sub` la String ("1", khong phai so 1) — xem `.bangiao/thay-doi-jwt.md` §4.1.
//! - 401 o tang guard co body envelope `{success:false, message:...}`
//!   (vong 401-envelope, renderer `AuthFailure` o `src/app.rs`); test
//!   assert ca status lan body tung ly do (Missing/Invalid/Expired).
//! - Test client moi request bat dau voi cookie jar rong (khong mang session
//!   tu request truoc) nen `.token(...)` khong kem `acting_as` la Bearer thuan.
//! - Secret de ky token gia lay tu bien moi truong `JWT_SECRET` truoc (CI
//!   sinh moi run), fallback `.env.testing` (hoac `.env`) local khi chay tay — KHONG
//!   hardcode, KHONG in ra log.
//! - `typ`/`sid` la claim bat buoc: token gia phai co ca hai thi moi
//!   "hop le ve hinh thuc" (xem ke-hoach-2token §8.5).

use app::models::User;
use base64::Engine as _;
use laravel::db::{self, col, values};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;
use sha2::{Digest, Sha256};

const ACCESS_TTL_SECS: u64 = 1440 * 60; // 86_400 (1 ngay)
const REFRESH_TTL_SECS: u64 = 20160 * 60; // 1_209_600 (14 ngay)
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

/// Secret test-only: bien moi truong process `JWT_SECRET` truoc (CI sinh
/// moi run, `.github/workflows/ci.yml`), fallback file `.env.testing` (hoac
/// `.env`) local khi chay tay. Chi dung de ky token gia trong test — khong in,
/// khong commit.
fn test_secret() -> String {
    if let Ok(secret) = std::env::var("JWT_SECRET")
        && !secret.trim().is_empty()
    {
        return secret.trim().to_string();
    }
    // Same file the app reads in tests: `.env.testing` wins over `.env` when present.
    let dir = env!("CARGO_MANIFEST_DIR");
    let env = std::fs::read_to_string(format!("{dir}/.env.testing"))
        .or_else(|_| std::fs::read_to_string(format!("{dir}/.env")))
        .expect(".env.testing hoac .env phai ton tai de test JWT");
    env.lines()
        .find_map(|line| line.strip_prefix("JWT_SECRET="))
        .map(|v| v.trim().trim_matches('"').to_string())
        .filter(|v| !v.is_empty())
        .expect("JWT_SECRET phai co trong .env (test-only, local) hoac bien moi truong JWT_SECRET")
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

fn claims_with(user_id: u64, iat: u64, exp: u64, typ: &str, sid: &str, jti: &str) -> Value {
    json!({
        "iss": "laranas",
        "sub": user_id.to_string(),
        "iat": iat,
        "exp": exp,
        "nbf": iat,
        "jti": jti,
        "typ": typ,
        "sid": sid,
    })
}

fn base_claims(user_id: u64, iat: u64, exp: u64) -> Value {
    claims_with(
        user_id,
        iat,
        exp,
        "access",
        &uuid::Uuid::new_v4().to_string(),
        &uuid::Uuid::new_v4().to_string(),
    )
}

fn base_refresh_claims(user_id: u64, iat: u64, exp: u64) -> Value {
    claims_with(
        user_id,
        iat,
        exp,
        "refresh",
        &uuid::Uuid::new_v4().to_string(),
        &uuid::Uuid::new_v4().to_string(),
    )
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

fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

async fn login_token(app: &Application, username: &str) -> String {
    login_pair(app, username).await.0
}

/// Login that, tra `(access_token, refresh_token)`.
async fn login_pair(app: &Application, username: &str) -> (String, String) {
    let res = app
        .post("/api/v1/auth/login")
        .json(json!({ "username": username, "password": "password" }))
        .await;
    res.assert_ok();
    let body = res.json();
    (
        body["access_token"]
            .as_str()
            .expect("login phai tra access_token")
            .to_string(),
        body["refresh_token"]
            .as_str()
            .expect("login phai tra refresh_token")
            .to_string(),
    )
}

#[laravel::test]
async fn login_returns_token_pair_with_valid_claims(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let res = app
        .post("/api/v1/auth/login")
        .json(json!({ "username": "alice", "password": "password" }))
        .await;
    res.assert_ok();
    let body = res.json();
    assert_eq!(body["success"].as_bool(), Some(true));
    assert_eq!(body["token_type"].as_str(), Some("bearer"));
    assert_eq!(body["expires_in"].as_u64(), Some(ACCESS_TTL_SECS));
    assert_eq!(body["data"]["user"]["username"].as_str(), Some("alice"));
    let access = body["access_token"].as_str().expect("access_token la string");
    let refresh = body["refresh_token"].as_str().expect("refresh_token la string");
    assert_eq!(access.split('.').count(), 3, "access token phai co 3 phan JWT");
    assert_eq!(refresh.split('.').count(), 3, "refresh token phai co 3 phan JWT");

    let access_claims = decode_payload(access);
    let refresh_claims = decode_payload(refresh);
    for claims in [&access_claims, &refresh_claims] {
        assert_eq!(claims["iss"].as_str(), Some("laranas"));
        assert_eq!(claims["sub"].as_str(), Some(user.id.to_string()).as_deref());
        assert_eq!(claims["nbf"].as_u64(), claims["iat"].as_u64());
        assert!(claims["jti"].as_str().is_some_and(|j| !j.is_empty()), "jti phai co");
        assert!(claims["sid"].as_str().is_some_and(|s| !s.is_empty()), "sid phai co");
        assert!(
            claims["iat"]
                .as_u64()
                .is_some_and(|iat| iat <= now_secs() && now_secs() - iat < 60)
        );
    }
    assert_eq!(access_claims["typ"].as_str(), Some("access"));
    assert_eq!(refresh_claims["typ"].as_str(), Some("refresh"));
    assert_eq!(
        access_claims["sid"], refresh_claims["sid"],
        "cap token cung phien phai chung sid"
    );
    assert_ne!(
        access_claims["jti"], refresh_claims["jti"],
        "jti moi token phai khac nhau"
    );
    assert_eq!(
        access_claims["exp"].as_u64().unwrap() - access_claims["iat"].as_u64().unwrap(),
        ACCESS_TTL_SECS
    );
    assert_eq!(
        refresh_claims["exp"].as_u64().unwrap() - refresh_claims["iat"].as_u64().unwrap(),
        REFRESH_TTL_SECS
    );

    // Verify chu ky ca 2 token bang secret that: token that phai decode duoc.
    let key = jsonwebtoken::DecodingKey::from_secret(test_secret().as_bytes()).expect("decoding key");
    let mut validation = jsonwebtoken::Validation::new(jsonwebtoken::Algorithm::HS256);
    validation.set_issuer(&["laranas"]);
    jsonwebtoken::decode::<Value>(access, &key, &validation).expect("chu ky access token phai hop le");
    jsonwebtoken::decode::<Value>(refresh, &key, &validation).expect("chu ky refresh token phai hop le");
    Ok(())
}

#[laravel::test]
async fn register_returns_token(app: Application) -> laravel::Result<()> {
    let admin = make_user("admin").await?;
    app::services::permissions::assign_role(admin.id, "admin").await?;
    let res = app
        .post("/api/v1/auth/register")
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
    let refresh = body["refresh_token"].as_str().expect("register phai tra refresh_token");
    assert_eq!(refresh.split('.').count(), 3, "refresh token phai co 3 phan JWT");
    assert_eq!(decode_payload(refresh)["typ"].as_str(), Some("refresh"));
    assert_eq!(body["data"]["user"]["username"].as_str(), Some("carol"));
    Ok(())
}

#[laravel::test]
async fn bearer_authenticates_protected_route_without_session(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let token = login_token(&app, "alice").await;
    // Khong acting_as, khong cookie tu request truoc (jar rong) -> Bearer thuan.
    let profile = app.post("/api/v1/auth/profile").token(&token).json(json!({})).await;
    profile.assert_ok();
    assert_eq!(profile.json()["username"].as_str(), Some("alice"));
    let folders = app.post("/api/v1/auth/my-folder").token(&token).json(json!({})).await;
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
        .post("/api/v1/auth/login")
        .json(json!({ "username": "bob", "password": "password" }))
        .await;
    bob_login.assert_ok();
    let token = login_token(&app, "alice").await;
    let res = app
        .post("/api/v1/auth/profile")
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
        .post("/api/v1/auth/login")
        .json(json!({ "username": "alice", "password": "password" }))
        .await;
    login_res.assert_ok();

    // Token rac + co session hop le -> van 401 envelope credentials().
    let res = app
        .post("/api/v1/auth/profile")
        .with_cookies_from(&login_res)
        .token("khong-phai-token")
        .json(json!({}))
        .await;
    res.assert_unauthorized();
    assert_eq!(
        res.json(),
        json!({ "success": false, "message": "Thông tin đăng nhập không đúng." })
    );
    // Token ky bang secret sai + co session hop le -> van 401.
    let wrong = forge_token(
        "sai-secret-du-dai-32-ky-tu-xxxxxx",
        base_claims(user.id, now, now + ACCESS_TTL_SECS),
    );
    let res = app
        .post("/api/v1/auth/profile")
        .with_cookies_from(&login_res)
        .token(&wrong)
        .json(json!({}))
        .await;
    res.assert_unauthorized();
    assert_eq!(
        res.json(),
        json!({ "success": false, "message": "Thông tin đăng nhập không đúng." })
    );
    // Token dung secret nhung sub la user khong ton tai -> 401.
    let ghost = forge_token(&secret, base_claims(999_999, now, now + ACCESS_TTL_SECS));
    let res = app.post("/api/v1/auth/profile").token(&ghost).json(json!({})).await;
    res.assert_unauthorized();
    assert_eq!(
        res.json(),
        json!({ "success": false, "message": "Thông tin đăng nhập không đúng." })
    );
    Ok(())
}

#[laravel::test]
async fn missing_token_is_rejected(app: Application) {
    let res = app.post("/api/v1/auth/profile").json(json!({})).await;
    res.assert_unauthorized();
    assert_eq!(
        res.json(),
        json!({ "success": false, "message": "Thông tin đăng nhập không đúng." }),
        "guard guest (khong Bearer + khong session) phai tra envelope credentials()"
    );
}

#[laravel::test]
async fn expired_bearer_is_rejected(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let secret = test_secret();
    let now = now_secs();
    let expired = forge_token(&secret, base_claims(user.id, now - 3600, now - 60));
    let res = app.post("/api/v1/auth/profile").token(&expired).json(json!({})).await;
    res.assert_unauthorized();
    assert_eq!(
        res.json(),
        json!({ "success": false, "message": "Phiên đăng nhập đã hết hạn, vui lòng đăng nhập lại." }),
        "access token het exp phai tra envelope token_expired(), khong phai credentials()"
    );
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
    let res = app
        .post("/api/v1/auth/profile")
        .token(forge_token(&secret, no_jti))
        .json(json!({}))
        .await;
    res.assert_unauthorized();
    assert_eq!(
        res.json(),
        json!({ "success": false, "message": "Thông tin đăng nhập không đúng." })
    );
    // Thieu `iss`.
    let mut no_iss = base_claims(user.id, now, now + ACCESS_TTL_SECS);
    no_iss.as_object_mut().unwrap().remove("iss");
    let res = app
        .post("/api/v1/auth/profile")
        .token(forge_token(&secret, no_iss))
        .json(json!({}))
        .await;
    res.assert_unauthorized();
    assert_eq!(
        res.json(),
        json!({ "success": false, "message": "Thông tin đăng nhập không đúng." })
    );
    // Sai `iss`.
    let mut wrong_iss = base_claims(user.id, now, now + ACCESS_TTL_SECS);
    wrong_iss["iss"] = json!("ung-dung-khac");
    let res = app
        .post("/api/v1/auth/profile")
        .token(forge_token(&secret, wrong_iss))
        .json(json!({}))
        .await;
    res.assert_unauthorized();
    assert_eq!(
        res.json(),
        json!({ "success": false, "message": "Thông tin đăng nhập không đúng." })
    );
    // Thieu `typ` (claim bat buoc vong 2-token) -> decode fail -> 401.
    let mut no_typ = base_claims(user.id, now, now + ACCESS_TTL_SECS);
    no_typ.as_object_mut().unwrap().remove("typ");
    let res = app
        .post("/api/v1/auth/profile")
        .token(forge_token(&secret, no_typ))
        .json(json!({}))
        .await;
    res.assert_unauthorized();
    assert_eq!(
        res.json(),
        json!({ "success": false, "message": "Thông tin đăng nhập không đúng." })
    );
    Ok(())
}

#[laravel::test]
async fn bearer_for_deleted_user_is_rejected(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let token = login_token(&app, "alice").await;
    user.delete().await?;
    let res = app.post("/api/v1/auth/profile").token(&token).json(json!({})).await;
    res.assert_unauthorized();
    assert_eq!(
        res.json(),
        json!({ "success": false, "message": "Thông tin đăng nhập không đúng." })
    );
    Ok(())
}

#[laravel::test]
async fn refresh_with_refresh_token_rotates_pair(app: Application) -> laravel::Result<()> {
    let _user = make_user("alice").await?;
    let (old_access, old_refresh) = login_pair(&app, "alice").await;
    let old_access_claims = decode_payload(&old_access);
    let old_refresh_claims = decode_payload(&old_refresh);

    let res = app
        .post("/api/v1/auth/refresh")
        .token(&old_refresh)
        .json(json!({}))
        .await;
    res.assert_ok();
    let body = res.json();
    assert_eq!(body["success"].as_bool(), Some(true));
    assert_eq!(body["token_type"].as_str(), Some("bearer"));
    assert_eq!(body["expires_in"].as_u64(), Some(ACCESS_TTL_SECS));
    let new_access = body["access_token"].as_str().expect("access_token").to_string();
    let new_refresh = body["refresh_token"].as_str().expect("refresh_token").to_string();
    assert_ne!(new_access, old_access);
    assert_ne!(new_refresh, old_refresh);
    let new_access_claims = decode_payload(&new_access);
    let new_refresh_claims = decode_payload(&new_refresh);
    // Cung sid, cung sub; jti moi; access moi song dung 1 ngay.
    assert_eq!(new_access_claims["sid"], old_access_claims["sid"]);
    assert_eq!(new_refresh_claims["sid"], old_refresh_claims["sid"]);
    assert_eq!(new_access_claims["sub"], old_access_claims["sub"]);
    assert_eq!(new_access_claims["typ"].as_str(), Some("access"));
    assert_eq!(new_refresh_claims["typ"].as_str(), Some("refresh"));
    assert_ne!(new_access_claims["jti"], old_access_claims["jti"]);
    assert_ne!(new_refresh_claims["jti"], old_refresh_claims["jti"]);
    assert_eq!(
        new_access_claims["exp"].as_u64().unwrap() - new_access_claims["iat"].as_u64().unwrap(),
        ACCESS_TTL_SECS
    );
    // Refresh moi GIU NGUYEN moc tuyet doi cu (khong truot 14 ngay).
    assert_eq!(
        new_refresh_claims["exp"], old_refresh_claims["exp"],
        "refresh moi phai giu nguyen exp tuyet doi"
    );

    // Access moi dung duoc. Access cu VAN dung duoc toi het `exp` (toi
    // da 1 ngay): xoay vong chi thu hoi row refresh cu (ke-hoach-2token
    // §3.3 buoc 9), khong blacklist `jti` access cu — handler refresh
    // chi nhan refresh token nen khong biet `jti` access cu; gioi han
    // nay cung loai voi §9.4 (logout bang refresh token). Test ghim
    // hanh vi nay (200), khong phai 401 nhu bang §8.5 ghi.
    app.post("/api/v1/auth/my-folder")
        .token(&new_access)
        .json(json!({}))
        .await
        .assert_ok();
    app.post("/api/v1/auth/my-folder")
        .token(&old_access)
        .json(json!({}))
        .await
        .assert_ok();
    // Refresh cu da xoay vong -> refresh lai phai 401.
    app.post("/api/v1/auth/refresh")
        .token(&old_refresh)
        .json(json!({}))
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn refresh_rotation_keeps_absolute_expiry(app: Application) -> laravel::Result<()> {
    let _user = make_user("alice").await?;
    let (_access1, refresh1) = login_pair(&app, "alice").await;
    let exp1 = decode_payload(&refresh1)["exp"].as_u64().unwrap();
    let sid1 = decode_payload(&refresh1)["sid"].as_str().unwrap().to_string();
    let res2 = app.post("/api/v1/auth/refresh").token(&refresh1).json(json!({})).await;
    res2.assert_ok();
    let refresh2 = res2.json()["refresh_token"].as_str().unwrap().to_string();
    let res3 = app.post("/api/v1/auth/refresh").token(&refresh2).json(json!({})).await;
    res3.assert_ok();
    let refresh3 = res3.json()["refresh_token"].as_str().unwrap().to_string();
    // Exp khong truot qua 2 lan xoay vong -> cua so 14 ngay khong gian ra.
    assert_eq!(decode_payload(&refresh3)["exp"].as_u64(), Some(exp1));
    assert_eq!(decode_payload(&refresh3)["sid"].as_str(), Some(sid1.as_str()));
    assert_ne!(decode_payload(&refresh3)["jti"], decode_payload(&refresh2)["jti"]);
    Ok(())
}

#[laravel::test]
async fn refresh_succeeds_with_refresh_token_when_access_expired(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let secret = test_secret();
    let now = now_secs();
    let (_access, refresh) = login_pair(&app, "alice").await;
    // Access token het exp (gia) -> guard chan 401, nhung refresh bang
    // refresh token that van doi duoc cap moi.
    let expired_access = forge_token(&secret, base_claims(user.id, now - DAY_SECS, now - 3600));
    app.post("/api/v1/auth/my-folder")
        .token(&expired_access)
        .json(json!({}))
        .await
        .assert_unauthorized();
    let res = app.post("/api/v1/auth/refresh").token(&refresh).json(json!({})).await;
    res.assert_ok();
    let body = res.json();
    assert_eq!(body["success"].as_bool(), Some(true));
    let new_access = body["access_token"].as_str().expect("access_token").to_string();
    let new_refresh = body["refresh_token"].as_str().expect("refresh_token").to_string();
    // Cap moi dung duoc ngay.
    app.post("/api/v1/auth/my-folder")
        .token(&new_access)
        .json(json!({}))
        .await
        .assert_ok();
    // Refresh cu da xoay vong -> refresh lai phai 401.
    app.post("/api/v1/auth/refresh")
        .token(&refresh)
        .json(json!({}))
        .await
        .assert_unauthorized();
    let _ = new_refresh;
    Ok(())
}

#[laravel::test]
async fn refresh_beyond_14_day_window_is_rejected(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let secret = test_secret();
    let now = now_secs();

    // Case 1: refresh token het exp (iat 15 ngay truoc, exp da qua) ->
    // 401 + token_expired() (buoc 4, ke-hoach-2token §3.3).
    let stale = forge_token(
        &secret,
        base_refresh_claims(user.id, now - 15 * DAY_SECS, now - 14 * DAY_SECS),
    );
    let res = app.post("/api/v1/auth/refresh").token(&stale).json(json!({})).await;
    res.assert_unauthorized();
    let body = res.json();
    assert_eq!(body["success"].as_bool(), Some(false));
    assert_eq!(
        body["message"].as_str(),
        Some("Phiên đăng nhập đã hết hạn, vui lòng đăng nhập lại."),
        "refresh token het exp phai tra token_expired()"
    );

    // Case 2: refresh token con exp nhung row DB da het `expires_at` ->
    // 401 + token_expired() (buoc 7).
    let (_access, refresh) = login_pair(&app, "alice").await;
    let jti = decode_payload(&refresh)["jti"].as_str().unwrap().to_string();
    let past = Timestamp::from_second(now as i64 - 3600).expect("timestamp qua khu");
    db::table("refresh_tokens")
        .filter(col("jti_hash").eq(sha256_hex(&jti)))
        .update(values! { expires_at: past })
        .await?;
    let res = app.post("/api/v1/auth/refresh").token(&refresh).json(json!({})).await;
    res.assert_unauthorized();
    let body = res.json();
    assert_eq!(body["success"].as_bool(), Some(false));
    assert_eq!(
        body["message"].as_str(),
        Some("Phiên đăng nhập đã hết hạn, vui lòng đăng nhập lại."),
        "row refresh token het expires_at phai tra token_expired()"
    );
    Ok(())
}

#[laravel::test]
async fn refresh_for_deleted_user_is_rejected(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let (_access, refresh) = login_pair(&app, "alice").await;
    user.delete().await?;
    // User xoa -> row refresh token cung bi xoa theo (FK cascade) nen
    // refresh roi vao buoc 5 (khong co row) -> 401 credentials().
    let res = app.post("/api/v1/auth/refresh").token(&refresh).json(json!({})).await;
    res.assert_unauthorized();
    assert_eq!(res.json()["success"].as_bool(), Some(false));
    Ok(())
}

#[laravel::test]
async fn refresh_without_bearer_is_rejected(app: Application) {
    let res = app.post("/api/v1/auth/refresh").json(json!({})).await;
    res.assert_unauthorized();
    assert_eq!(res.json()["success"].as_bool(), Some(false));
}

#[laravel::test]
async fn refresh_with_access_token_is_rejected(app: Application) -> laravel::Result<()> {
    let _user = make_user("alice").await?;
    let (access, _refresh) = login_pair(&app, "alice").await;
    // Access token hop le 100% van bi tu choi o buoc 3 (typ != "refresh").
    let res = app.post("/api/v1/auth/refresh").token(&access).json(json!({})).await;
    res.assert_unauthorized();
    let body = res.json();
    assert_eq!(body["success"].as_bool(), Some(false));
    assert_eq!(body["message"].as_str(), Some("Thông tin đăng nhập không đúng."));
    Ok(())
}

#[laravel::test]
async fn refresh_with_revoked_refresh_token_revokes_family(app: Application) -> laravel::Result<()> {
    let _user = make_user("alice").await?;
    let (_access1, refresh1) = login_pair(&app, "alice").await;
    let res1 = app.post("/api/v1/auth/refresh").token(&refresh1).json(json!({})).await;
    res1.assert_ok();
    let refresh2 = res1.json()["refresh_token"].as_str().unwrap().to_string();
    // Tai su dung refresh token cu (da xoay vong) -> 401 + thu hoi ca family.
    app.post("/api/v1/auth/refresh")
        .token(&refresh1)
        .json(json!({}))
        .await
        .assert_unauthorized();
    // Refresh token moi (vua cap o lan 1) cung chet theo family.
    app.post("/api/v1/auth/refresh")
        .token(&refresh2)
        .json(json!({}))
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn refresh_with_unknown_refresh_token_is_rejected(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let secret = test_secret();
    let now = now_secs();
    // Refresh token tu ky dung secret, jti ngau nhien, exp tuong lai,
    // khong co row DB -> 401 credentials() (buoc 5, khong phai token_expired()).
    let unknown = forge_token(&secret, base_refresh_claims(user.id, now, now + REFRESH_TTL_SECS));
    let res = app.post("/api/v1/auth/refresh").token(&unknown).json(json!({})).await;
    res.assert_unauthorized();
    let body = res.json();
    assert_eq!(body["success"].as_bool(), Some(false));
    assert_eq!(body["message"].as_str(), Some("Thông tin đăng nhập không đúng."));
    Ok(())
}

#[laravel::test]
async fn guard_rejects_refresh_token(app: Application) -> laravel::Result<()> {
    let _user = make_user("alice").await?;
    let (_access, refresh) = login_pair(&app, "alice").await;
    // Refresh token dua vao guard (route can access token) -> 401
    // envelope credentials() (khong phai token_expired()).
    let res = app.post("/api/v1/auth/profile").token(&refresh).json(json!({})).await;
    res.assert_unauthorized();
    assert_eq!(
        res.json(),
        json!({ "success": false, "message": "Thông tin đăng nhập không đúng." })
    );
    Ok(())
}

#[laravel::test]
async fn logout_with_bearer_blacklists_token(app: Application) -> laravel::Result<()> {
    let _user = make_user("alice").await?;
    let (access, refresh) = login_pair(&app, "alice").await;
    let res = app.post("/api/v1/auth/logout").token(&access).json(json!({})).await;
    res.assert_ok();
    assert_eq!(res.json()["message"].as_str(), Some("Đăng xuất thành công"));
    // Access sau logout het dung duoc o API...
    let res = app.post("/api/v1/auth/profile").token(&access).json(json!({})).await;
    res.assert_unauthorized();
    assert_eq!(
        res.json(),
        json!({ "success": false, "message": "Thông tin đăng nhập không đúng." }),
        "access token da logout (jti blacklist) phai tra envelope credentials()"
    );
    // ... refresh token cua phien do cung chet (thu hoi theo sid)...
    app.post("/api/v1/auth/refresh")
        .token(&refresh)
        .json(json!({}))
        .await
        .assert_unauthorized();
    // ... va refresh bang chinh access token cung 401 (typ != "refresh").
    app.post("/api/v1/auth/refresh")
        .token(&access)
        .json(json!({}))
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn logout_with_expired_bearer_succeeds_and_revokes_refresh(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let secret = test_secret();
    let now = now_secs();
    let (access, refresh) = login_pair(&app, "alice").await;
    let access_claims = decode_payload(&access);
    let sid = access_claims["sid"].as_str().unwrap();
    let jti = access_claims["jti"].as_str().unwrap();
    // Gia access token het exp nhung GIU NGUYEN sid + jti cua access
    // token that (logout blacklist dung jti nay + thu hoi family theo
    // sid nay) — logout da doi ra ngoai guard nen khong con 401 (F1).
    let expired = forge_token(
        &secret,
        claims_with(user.id, now - DAY_SECS, now - 3600, "access", sid, jti),
    );
    let res = app.post("/api/v1/auth/logout").token(&expired).json(json!({})).await;
    res.assert_ok();
    assert_eq!(res.json()["message"].as_str(), Some("Đăng xuất thành công"));
    // Refresh token that cua cung phien (cung sid) da bi thu hoi.
    app.post("/api/v1/auth/refresh")
        .token(&refresh)
        .json(json!({}))
        .await
        .assert_unauthorized();
    // Access token that cung chet (jti cua no da bi blacklist).
    let res = app.post("/api/v1/auth/profile").token(&access).json(json!({})).await;
    res.assert_unauthorized();
    assert_eq!(
        res.json(),
        json!({ "success": false, "message": "Thông tin đăng nhập không đúng." })
    );
    Ok(())
}

#[laravel::test]
async fn logout_revokes_refresh_token(app: Application) -> laravel::Result<()> {
    let _user = make_user("alice").await?;
    let (access, refresh) = login_pair(&app, "alice").await;
    app.post("/api/v1/auth/logout")
        .token(&access)
        .json(json!({}))
        .await
        .assert_ok();
    app.post("/api/v1/auth/refresh")
        .token(&refresh)
        .json(json!({}))
        .await
        .assert_unauthorized();
    let res = app.post("/api/v1/auth/profile").token(&access).json(json!({})).await;
    res.assert_unauthorized();
    assert_eq!(
        res.json(),
        json!({ "success": false, "message": "Thông tin đăng nhập không đúng." })
    );
    // Login lai (phien moi) van dung duoc.
    let res = app
        .post("/api/v1/auth/login")
        .json(json!({ "username": "alice", "password": "password" }))
        .await;
    res.assert_ok();
    Ok(())
}

#[laravel::test]
async fn logout_with_refresh_token_as_bearer_revokes_it(app: Application) -> laravel::Result<()> {
    let _user = make_user("alice").await?;
    let (access, refresh) = login_pair(&app, "alice").await;
    // Logout voi Bearer la refresh token -> 200, thu hoi truc tiep row do.
    let res = app.post("/api/v1/auth/logout").token(&refresh).json(json!({})).await;
    res.assert_ok();
    assert_eq!(res.json()["message"].as_str(), Some("Đăng xuất thành công"));
    app.post("/api/v1/auth/refresh")
        .token(&refresh)
        .json(json!({}))
        .await
        .assert_unauthorized();
    // GIOI HAN DA BIET (ke-hoach-2token §9.4): logout bang refresh token
    // KHONG blacklist access token cua phien do — access van dung duoc
    // toi het `exp` (toi da 1 ngay). Test ghim hanh vi nay (200), khong
    // phai 401 nhu bang §8.6 ghi (bang do mau thuan voi §9.4).
    app.post("/api/v1/auth/profile")
        .token(&access)
        .json(json!({}))
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn logout_with_invalid_bearer_is_rejected(app: Application) -> laravel::Result<()> {
    let _user = make_user("alice").await?;
    // Session THAT (cookie tu login) + Bearer rac -> logout 401 va
    // session KHONG bi xoa (fail-closed, khac logout cu nuot loi).
    let login_res = app
        .post("/api/v1/auth/login")
        .json(json!({ "username": "alice", "password": "password" }))
        .await;
    login_res.assert_ok();
    let res = app
        .post("/api/v1/auth/logout")
        .with_cookies_from(&login_res)
        .token("khong-phai-token")
        .json(json!({}))
        .await;
    res.assert_unauthorized();
    assert_eq!(res.json()["success"].as_bool(), Some(false));
    assert_eq!(res.json()["message"].as_str(), Some("Thông tin đăng nhập không đúng."));
    // Session van song: profile bang cookie cu van 200.
    app.post("/api/v1/auth/profile")
        .with_cookies_from(&login_res)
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
    app.post("/api/v1/auth/my-folder")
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
    app.post("/api/v1/auth/login")
        .json(json!({ "username": "alice", "password": "password" }))
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn session_post_without_xsrf_is_rejected_when_cross_site(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    // Gia lap request cross-site: Sec-Fetch-Site khong phai same-origin
    // thi CSRF phai doi token -> 403 + X-CSRF-Error. (Test client mac dinh
    // danh dau same-origin nen phai set header nay moi kiem duoc duong nay.)
    let res = app
        .post("/api/v1/auth/my-folder")
        .acting_as(&user)
        .header("sec-fetch-site", "cross-site")
        .json(json!({}))
        .await;
    assert_eq!(
        res.status(),
        403,
        "session POST cross-site khong XSRF phai 403, body: {}",
        res.text()
    );
    assert_eq!(
        res.header("x-csrf-error").unwrap_or_default(),
        "token-mismatch",
        "thieu header X-CSRF-Error"
    );
    Ok(())
}
