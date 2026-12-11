//! CSRF token mismatch rendering (Requirements 7.1-7.4, 7.6): Inertia requests get a 303 back
//! redirect with a flash `status`; every other request keeps the framework's 403 response.

use app::models::User;
use app::services::messages;
use laravel::model::create;
use laravel::testing::prelude::*;

const URL: &str = "/api/v1/auth/my-folder";

async fn make_user(username: &str) -> laravel::Result<User> {
    create!(User {
        name: "Test User",
        username: username,
        password: "password",
    })
    .await
}

#[laravel::test]
async fn inertia_token_mismatch_redirects_back_with_status_flash(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let res = app
        .post(URL)
        .acting_as(&user)
        .from("/")
        .header("X-Inertia", "true")
        .header("sec-fetch-site", "cross-site")
        .json(json!({}))
        .await;
    assert_eq!(res.status(), 303, "body: {}", res.text());
    res.assert_redirect_back()
        .assert_session_has("status", messages::page_expired());
    Ok(())
}

#[laravel::test]
async fn non_inertia_token_mismatch_keeps_framework_403(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    let res = app
        .post(URL)
        .acting_as(&user)
        .from("/")
        .header("sec-fetch-site", "cross-site")
        .json(json!({}))
        .await;
    assert_eq!(res.status(), 403, "body: {}", res.text());
    assert_eq!(res.header("x-csrf-error").unwrap_or_default(), "token-mismatch");
    assert!(res.header("location").is_none(), "403 must not redirect");
    Ok(())
}

#[laravel::test]
async fn inertia_403_that_is_not_token_mismatch_is_unchanged(app: Application) -> laravel::Result<()> {
    let user = make_user("thuong").await?;
    // Same-origin (test client default): CSRF passes, the admin guard rejects.
    let res = app
        .post("/api/v1/admin/list-user")
        .acting_as(&user)
        .from("/")
        .header("X-Inertia", "true")
        .json(json!({}))
        .await;
    assert_eq!(res.status(), 403, "body: {}", res.text());
    assert!(res.header("x-csrf-error").is_none());
    assert!(res.header("location").is_none(), "403 must not redirect");
    Ok(())
}
