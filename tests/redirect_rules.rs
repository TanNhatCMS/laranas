use app::models::User;
use laravel::testing::prelude::*;
use serde_json::json;

fn external_origin_app() -> Application {
    app::testing::configure()
        .with_envs([("MISSING_PAGE_REDIRECTOR_EXTERNAL_ORIGINS", "https://example.org")])
        .create()
}

#[laravel::test]
async fn admin_can_create_edit_and_delete_a_live_redirect(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    app.get("/old-page")
        .await
        .assert_status(302)
        .assert_header("location", "/");
    let create = app
        .post("/api/v1/admin/redirect-rules/create")
        .acting_as(&admin)
        .json(json!({ "from": "/old-page", "to": "/new-page", "status": 301 }))
        .await;
    create.assert_ok();
    let id = create.json()["data"]["id"].as_u64().expect("id");
    let list = app.get("/api/v1/admin/redirect-rules").acting_as(&admin).await;
    list.assert_ok();
    assert_eq!(list.json()["data"]["rules"][0]["from"], "/old-page");
    app.get("/old-page")
        .await
        .assert_status(301)
        .assert_header("location", "/new-page");

    app.post("/api/v1/admin/redirect-rules/update")
        .acting_as(&admin)
        .json(json!({ "id": id, "from": "/old-page", "to": "/another-page", "status": 302 }))
        .await
        .assert_ok();
    app.get("/old-page")
        .await
        .assert_status(302)
        .assert_header("location", "/another-page");

    app.post("/api/v1/admin/redirect-rules/delete")
        .acting_as(&admin)
        .json(json!({ "id": id }))
        .await
        .assert_ok();
    app.get("/old-page")
        .await
        .assert_status(302)
        .assert_header("location", "/");
    app.post("/api/v1/admin/redirect-rules/delete")
        .acting_as(&admin)
        .json(json!({ "id": id }))
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn redirect_rules_reject_unauthorized_invalid_and_duplicate_inputs(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let member = User::factory().member().create().await?;
    let manager = User::factory().manager().create().await?;
    let valid = json!({ "from": "/old", "to": "/new", "status": 302 });
    app.post("/api/v1/admin/redirect-rules/create")
        .json(valid.clone())
        .await
        .assert_unauthorized();
    for user in [&member, &manager] {
        app.post("/api/v1/admin/redirect-rules/create")
            .acting_as(user)
            .json(valid.clone())
            .await
            .assert_forbidden();
        app.post("/api/v1/admin/redirect-rules/update")
            .acting_as(user)
            .json(json!({ "id": 1 }))
            .await
            .assert_forbidden();
        app.post("/api/v1/admin/redirect-rules/delete")
            .acting_as(user)
            .json(json!({ "id": 1 }))
            .await
            .assert_forbidden();
    }
    for invalid in [
        json!({ "from": "/api/v1/old", "to": "/new", "status": 301 }),
        json!({ "from": "/old", "to": "//evil.example", "status": 301 }),
        json!({ "from": "/old", "to": "https://evil.example", "status": 301 }),
        json!({ "from": "/same", "to": "/same", "status": 301 }),
        json!({ "from": "/old", "to": "/new", "status": 200 }),
        json!({ "from": "old", "to": "/new", "status": 301 }),
    ] {
        app.post("/api/v1/admin/redirect-rules/create")
            .acting_as(&admin)
            .json(invalid)
            .await
            .assert_bad_request();
    }
    app.post("/api/v1/admin/redirect-rules/create")
        .acting_as(&admin)
        .json(valid.clone())
        .await
        .assert_ok();
    app.post("/api/v1/admin/redirect-rules/create")
        .acting_as(&admin)
        .json(valid)
        .await
        .assert_bad_request();
    Ok(())
}

#[laravel::test]
async fn patterns_match_and_api_paths_are_not_redirected(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    app.post("/api/v1/admin/redirect-rules/create")
        .acting_as(&admin)
        .json(json!({ "from": "/legacy/{slug}", "to": "/new/{slug}", "status": 307 }))
        .await
        .assert_ok();
    app.get("/legacy/folder")
        .await
        .assert_status(307)
        .assert_header("location", "/new/folder");
    app.get("/api/v1/legacy/folder").await.assert_not_found();
    Ok(())
}

#[laravel::test(app = external_origin_app)]
async fn external_redirects_require_an_allowed_origin(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    app.post("/api/v1/admin/redirect-rules/create")
        .acting_as(&admin)
        .json(json!({ "from": "/external", "to": "https://example.org/new", "status": 302 }))
        .await
        .assert_ok();
    app.get("/external")
        .await
        .assert_status(302)
        .assert_header("location", "https://example.org/new");
    app.post("/api/v1/admin/redirect-rules/create")
        .acting_as(&admin)
        .json(json!({ "from": "/untrusted", "to": "https://evil.example/new", "status": 302 }))
        .await
        .assert_bad_request();
    Ok(())
}
