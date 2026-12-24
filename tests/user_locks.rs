//! `POST /api/v1/admin/users/lock`: an admin locks and unlocks an account.

use app::models::User;
use laravel::db::{self, col};
use laravel::testing::prelude::*;
use serde_json::json;

const PASSWORD: &str = "password";
const LOCK: &str = "/api/v1/admin/users/lock";

/// `(access_token, refresh_token)` from a real login.
async fn login_pair(app: &Application, user: &User) -> (String, String) {
    let res = app
        .post("/api/v1/auth/login")
        .json(json!({ "username": user.username, "password": PASSWORD }))
        .await;
    res.assert_ok();
    let body = res.json();
    (
        body["access_token"].as_str().expect("access_token").to_string(),
        body["refresh_token"].as_str().expect("refresh_token").to_string(),
    )
}

async fn lock(app: &Application, admin: &User, user_id: u64, locked: bool) -> laravel::testing::TestResponse {
    app.post(LOCK)
        .acting_as(admin)
        .json(json!({ "user_id": user_id, "locked": locked }))
        .await
}

#[laravel::test]
async fn locking_ends_tokens_and_blocks_sign_in(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let user = User::factory().with_password(PASSWORD).create().await?;
    let (access, refresh) = login_pair(&app, &user).await;

    let res = lock(&app, &admin, user.id, true).await;
    res.assert_ok();
    assert!(!res.json()["data"]["user"]["disabled_at"].is_null());

    app.post("/api/v1/storage/usage")
        .token(&access)
        .await
        .assert_unauthorized();
    app.post("/api/v1/auth/refresh")
        .json(json!({ "refresh_token": refresh }))
        .await
        .assert_unauthorized();
    let open = db::table("refresh_tokens")
        .filter(col("user_id").eq(user.id) & col("revoked_at").is_null())
        .count()
        .await?;
    assert_eq!(open, 0);
    app.post("/api/v1/auth/login")
        .json(json!({ "username": user.username, "password": PASSWORD }))
        .await
        .assert_forbidden();
    // Wrong password still reads as wrong credentials, not as a locked account.
    app.post("/api/v1/auth/login")
        .json(json!({ "username": user.username, "password": "wrong" }))
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn unlocking_lets_the_user_sign_in_again(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let user = User::factory().with_password(PASSWORD).create().await?;
    lock(&app, &admin, user.id, true).await.assert_ok();

    let res = lock(&app, &admin, user.id, false).await;
    res.assert_ok();
    assert!(res.json()["data"]["user"]["disabled_at"].is_null());
    let (access, _) = login_pair(&app, &user).await;
    app.post("/api/v1/storage/usage").token(&access).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn a_locked_users_session_stops_working(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let user = User::factory().with_password(PASSWORD).create().await?;
    let login = app
        .post("/api/v1/auth/login")
        .json(json!({ "username": user.username, "password": PASSWORD }))
        .await;
    login.assert_ok();
    app.post("/api/v1/storage/usage")
        .with_cookies_from(&login)
        .await
        .assert_ok();

    lock(&app, &admin, user.id, true).await.assert_ok();

    app.post("/api/v1/storage/usage")
        .with_cookies_from(&login)
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn lock_validates_input_and_role(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let member = User::factory().create().await?;

    lock(&app, &admin, admin.id, true).await.assert_bad_request();
    lock(&app, &admin, 999_999, true).await.assert_not_found();
    app.post(LOCK)
        .acting_as(&admin)
        .json(json!({ "user_id": member.id }))
        .await
        .assert_bad_request();
    lock(&app, &member, admin.id, true).await.assert_forbidden();
    app.post(LOCK)
        .json(json!({ "user_id": member.id, "locked": true }))
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn admin_user_listing_shows_the_lock(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let user = User::factory().create().await?;
    lock(&app, &admin, user.id, true).await.assert_ok();

    let res = app.get("/api/v1/admin/users").acting_as(&admin).await;
    res.assert_ok();
    let users = res.json()["data"]["users"]["data"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let row = users.iter().find(|u| u["id"] == user.id).expect("locked user listed");
    assert!(!row["disabled_at"].is_null());
    Ok(())
}
