//! Role dashboards: `/dashboard` sends each role to its own page; `POST /api/v1/dashboard` returns only
//! the widgets of the caller's role, each as `{data}` or `{error}`.
//! Access per role (guest → `/login`, missing role → `/`) is covered by `area_route_matrix_prop`.

use app::models::{File, Folder, User};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

#[laravel::test]
async fn guest_is_redirected_to_login(app: Application) -> laravel::Result<()> {
    app.get("/dashboard").await.assert_redirect_to("/login");
    Ok(())
}

#[laravel::test]
async fn dashboard_redirects_each_role_to_its_own_page(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let manager = User::factory().manager().create().await?;
    let admin = User::factory().admin().create().await?;
    for (user, target) in [
        (&member, "/member/dashboard"),
        (&manager, "/manager/dashboard"),
        (&admin, "/admin/dashboard"),
    ] {
        app.get("/dashboard").acting_as(user).await.assert_redirect_to(target);
    }
    Ok(())
}

async fn widgets(app: &Application, user: &User) -> Value {
    let response = app.post("/api/v1/dashboard").acting_as(user).json(json!({})).await;
    response.assert_ok();
    response.json()["data"]["widgets"].clone()
}

fn has(widgets: &Value, key: &str) -> bool {
    widgets.get(key).is_some()
}

#[laravel::test]
async fn dashboard_view_matches_page_and_enforces_role(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let manager = User::factory().manager().create().await?;
    let admin = User::factory().admin().create().await?;

    for user in [&member, &manager, &admin] {
        let response = app
            .post("/api/v1/dashboard")
            .acting_as(user)
            .json(json!({ "view": "member" }))
            .await;
        response.assert_ok();
        let widgets = &response.json()["data"]["widgets"];
        assert!(has(widgets, "storage") && has(widgets, "activity"));
        assert!(!has(widgets, "team_kpis") && !has(widgets, "health"));
        assert_eq!(widgets["activity"]["data"]["scope"], "own");
    }
    for user in [&manager, &admin] {
        let response = app
            .post("/api/v1/dashboard")
            .acting_as(user)
            .json(json!({ "view": "manager" }))
            .await;
        response.assert_ok();
        let widgets = &response.json()["data"]["widgets"];
        assert!(has(widgets, "team_kpis") && has(widgets, "activity"));
        assert!(!has(widgets, "storage") && !has(widgets, "health"));
        assert_eq!(widgets["activity"]["data"]["scope"], "team");
    }
    let response = app
        .post("/api/v1/dashboard")
        .acting_as(&admin)
        .json(json!({ "view": "admin" }))
        .await;
    response.assert_ok();
    let widgets = &response.json()["data"]["widgets"];
    assert!(has(widgets, "health") && has(widgets, "team_kpis"));
    assert!(!has(widgets, "storage"));
    assert_eq!(widgets["activity"]["data"]["scope"], "all");

    for (user, view) in [(&member, "manager"), (&member, "admin"), (&manager, "admin")] {
        app.post("/api/v1/dashboard")
            .acting_as(user)
            .json(json!({ "view": view }))
            .await
            .assert_forbidden();
    }
    app.post("/api/v1/dashboard")
        .acting_as(&admin)
        .json(json!({ "view": "unknown" }))
        .await
        .assert_bad_request();
    Ok(())
}

#[laravel::test]
async fn each_role_gets_only_its_widgets(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let manager = User::factory().manager().create().await?;
    let admin = User::factory().admin().create().await?;

    let w = widgets(&app, &member).await;
    assert!(has(&w, "storage") && has(&w, "activity"));
    assert!(
        !has(&w, "team_kpis") && !has(&w, "health"),
        "member must not get team or system widgets"
    );

    let w = widgets(&app, &manager).await;
    assert!(has(&w, "storage") && has(&w, "team_kpis") && has(&w, "failed_logins"));
    assert!(
        !has(&w, "health") && !has(&w, "queue"),
        "manager must not get system widgets"
    );

    let w = widgets(&app, &admin).await;
    for key in [
        "storage",
        "team_kpis",
        "health",
        "disks",
        "users",
        "security",
        "queue",
        "maintenance",
    ] {
        assert!(has(&w, key), "admin is missing widget {key}");
    }
    for (key, value) in w.as_object().expect("widgets object") {
        assert!(value.get("error").is_none(), "widget {key} failed: {value}");
    }
    Ok(())
}

#[laravel::test]
async fn member_storage_counts_only_own_files(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let other = User::factory().member().create().await?;
    let folder = Folder::factory().root().create().await?;
    File::factory()
        .for_(File::folder, &folder)
        .for_(File::user, &member)
        .image()
        .create()
        .await?;
    File::factory()
        .for_(File::folder, &folder)
        .for_(File::user, &other)
        .create()
        .await?;

    let w = widgets(&app, &member).await;
    assert_eq!(w["storage"]["data"]["file_count"], 1);
    assert_eq!(w["storage"]["data"]["by_type"][0]["type"], "image");
    assert_eq!(w["activity"]["data"]["scope"], "own");
    Ok(())
}

#[laravel::test]
async fn maintenance_widget_shows_the_last_run(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let before = widgets(&app, &admin).await;
    assert!(before["maintenance"]["data"]["runs"]["chunks:gc"].is_null());

    app::jobs::run_gc(24).await?;

    let after = widgets(&app, &admin).await;
    let run = &after["maintenance"]["data"]["runs"]["chunks:gc"];
    assert_eq!(run["succeeded"], true, "{run}");
    assert_eq!(run["report"]["deleted_blobs"], 0);
    assert!(after["maintenance"]["data"]["runs"]["chunks:tier"].is_null());
    Ok(())
}
