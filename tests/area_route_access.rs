//! Unit tests for area access (Req 9.14, 11.11, 11.12, 11.14).
//!
//! Routes are mounted globally (`src/routes/areas.rs`). Roles are granted with
//! `permissions::assign_role` only.

use app::models::User;
use app::services::permissions;
use laravel::testing::prelude::*;
use serde_json::json;

const ADMIN_API: &str = "/api/v1/admin/users";
const MANAGER_API: &str = "/api/v1/manager/share-links";
const PASSWORD: &str = "password";

async fn user_with_password() -> laravel::Result<User> {
    User::factory().with_password(PASSWORD).create().await
}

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

#[laravel::test]
async fn member_access_token_gets_403_on_an_admin_api_route(app: Application) -> laravel::Result<()> {
    let member = user_with_password().await?;
    let (access, _) = login_pair(&app, &member).await;

    app.get(ADMIN_API).token(&access).await.assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn refresh_token_gets_401_on_an_admin_api_route(app: Application) -> laravel::Result<()> {
    let member = user_with_password().await?;
    let (_, refresh) = login_pair(&app, &member).await;

    app.get(ADMIN_API).token(&refresh).await.assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn guest_page_routes_redirect_to_login(app: Application) -> laravel::Result<()> {
    for path in ["/share-links", "/manager/share-links", "/admin/users", "/admin/health"] {
        app.get(path).await.assert_redirect_to("/login");
    }
    Ok(())
}

#[laravel::test]
async fn pages_without_the_role_redirect_to_home(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let manager = User::factory().manager().create().await?;

    for path in [
        "/manager/share-links",
        "/manager/login-attempts",
        "/admin/users",
        "/admin/login-attempts",
        "/admin/health",
    ] {
        app.get(path).acting_as(&member).await.assert_redirect_to("/");
    }
    for path in ["/admin/users", "/admin/login-attempts", "/admin/health"] {
        app.get(path).acting_as(&manager).await.assert_redirect_to("/");
    }
    Ok(())
}

#[laravel::test]
async fn user_with_admin_and_manager_roles_is_admin(app: Application) -> laravel::Result<()> {
    let user = user_with_password().await?;
    permissions::assign_role(user.id, "manager").await?;
    permissions::assign_role(user.id, "admin").await?;
    let (access, _) = login_pair(&app, &user).await;

    app.get(ADMIN_API).token(&access).await.assert_ok();
    app.get(MANAGER_API).token(&access).await.assert_ok();
    let page = app.get("/admin/users").acting_as(&user).await;
    assert!(
        page.header("location").is_none(),
        "admin page redirected: {}",
        page.status()
    );
    Ok(())
}

#[laravel::test]
async fn role_change_applies_on_the_next_request(app: Application) -> laravel::Result<()> {
    let user = user_with_password().await?;
    let (access, _) = login_pair(&app, &user).await;

    app.get(ADMIN_API).token(&access).await.assert_forbidden();

    permissions::assign_role(user.id, "admin").await?;
    app.get(ADMIN_API).token(&access).await.assert_ok();

    permissions::remove_role(user.id, "admin").await?;
    app.get(ADMIN_API).token(&access).await.assert_forbidden();
    Ok(())
}
