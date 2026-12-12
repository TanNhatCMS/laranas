//! Role dashboards: `/dashboard` sends each role to its own page; each page carries only its role's data.
//! Access per role (guest → `/login`, missing role → `/`) is covered by `area_route_matrix_prop`.

use app::models::{File, Folder, User};
use laravel::testing::prelude::*;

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

#[laravel::test]
async fn member_page_shows_personal_stats(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let folder = Folder::factory().root().create().await?;
    File::factory()
        .for_(File::folder, &folder)
        .for_(File::user, &member)
        .image()
        .create()
        .await?;
    app.get("/member/dashboard")
        .acting_as(&member)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("personal.file_count", 1)
        .equals("personal.recent_files.0.type", "image")
        .missing("team")
        .missing("system");
    Ok(())
}

#[laravel::test]
async fn manager_page_shows_team_stats(app: Application) -> laravel::Result<()> {
    let manager = User::factory().manager().create().await?;
    app.get("/manager/dashboard")
        .acting_as(&manager)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("team.share_links.active", 0)
        .missing("personal")
        .missing("system");
    Ok(())
}

#[laravel::test]
async fn admin_page_shows_system_and_team_stats(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    User::factory().manager().create().await?;
    app.get("/admin/dashboard")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("system.admins", 1)
        .equals("system.managers", 1)
        .equals("system.total_users", 2)
        .equals("team.share_links.active", 0)
        .missing("personal");
    Ok(())
}
