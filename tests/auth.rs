use app::models::User;
use app::services::permissions;
use laravel::model::create;
use laravel::testing::prelude::*;

async fn make_user(username: &str) -> laravel::Result<User> {
    create!(User {
        name: "Test User",
        username: username,
        password: "password",
    })
    .await
}

async fn make_admin() -> laravel::Result<User> {
    let user = make_user("admin").await?;
    permissions::assign_role(user.id, "admin").await?;
    Ok(user)
}

#[laravel::test]
async fn login_succeeds_with_correct_credentials(app: Application) -> laravel::Result<()> {
    let user = make_user("alice").await?;
    app.post("/api/auth/login")
        .json(json!({ "username": "alice", "password": "password" }))
        .await
        .assert_ok()
        .assert_json(json!({ "success": true, "data": { "user": { "username": "alice" } } }))
        .assert_authenticated_as(&user);
    Ok(())
}

#[laravel::test]
async fn login_fails_with_wrong_password(app: Application) -> laravel::Result<()> {
    make_user("bob").await?;
    app.post("/api/auth/login")
        .json(json!({ "username": "bob", "password": "wrong-password" }))
        .await
        .assert_unauthorized()
        .assert_json(json!({ "success": false }));
    Ok(())
}

#[laravel::test]
async fn guests_cannot_read_profile(app: Application) {
    app.post("/api/auth/profile")
        .json(json!({}))
        .await
        .assert_unauthorized();
}

#[laravel::test]
async fn admin_can_register_a_user(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    app.post("/api/auth/register")
        .acting_as(&admin)
        .json(json!({
            "name": "Carol",
            "username": "carol",
            "password": "password",
            "password_confirmation": "password",
        }))
        .await
        .assert_created()
        .assert_json(json!({ "success": true, "data": { "user": { "username": "carol" } } }));
    Ok(())
}

#[laravel::test]
async fn non_admin_cannot_register_a_user(app: Application) -> laravel::Result<()> {
    let user = make_user("dave").await?;
    app.post("/api/auth/register")
        .acting_as(&user)
        .json(json!({
            "name": "Eve",
            "username": "eve",
            "password": "password",
            "password_confirmation": "password",
        }))
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn logout_clears_the_session(app: Application) -> laravel::Result<()> {
    let user = make_user("frank").await?;
    app.post("/api/auth/logout")
        .acting_as(&user)
        .json(json!({}))
        .await
        .assert_ok()
        .assert_guest();
    Ok(())
}
