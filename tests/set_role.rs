//! Unit tests for `POST /api/v1/admin/users/set-role` (Requirements 17.4-17.8).

use app::models::{Folder, User};
use app::services::access_grants;
use app::services::messages;
use app::services::permissions;
use laravel::model::create;
use laravel::testing::prelude::*;

const URL: &str = "/api/v1/admin/users/set-role";

async fn make_user(username: &str, role: Option<&str>) -> laravel::Result<User> {
    let user = create!(User {
        name: "Nguoi Dung",
        username: username,
        password: "password",
    })
    .await?;
    if let Some(role) = role {
        permissions::assign_role(user.id, role).await?;
    }
    Ok(user)
}

async fn global_roles(user: &User) -> laravel::Result<(bool, bool)> {
    Ok((user.has_role("admin").await?, user.has_role("manager").await?))
}

#[laravel::test]
async fn non_admin_gets_403_and_role_is_unchanged(app: Application) -> laravel::Result<()> {
    let manager = make_user("quanly", Some("manager")).await?;
    let member = make_user("thuong", None).await?;
    for actor in [&manager, &member] {
        app.post(URL)
            .acting_as(actor)
            .json(json!({ "user_id": member.id, "role": "admin" }))
            .await
            .assert_forbidden()
            .assert_json(json!({ "success": false, "message": messages::permission_denied() }));
    }
    assert_eq!(global_roles(&member).await?, (false, false));
    Ok(())
}

#[laravel::test]
async fn invalid_role_gets_400_and_role_is_unchanged(app: Application) -> laravel::Result<()> {
    let admin = make_user("admin", Some("admin")).await?;
    let target = make_user("muctieu", Some("manager")).await?;
    for role in [json!("superuser"), json!(""), json!(7), json!(null)] {
        app.post(URL)
            .acting_as(&admin)
            .json(json!({ "user_id": target.id, "role": role }))
            .await
            .assert_bad_request()
            .assert_json(json!({ "success": false, "message": messages::invalid_role() }));
    }
    app.post(URL)
        .acting_as(&admin)
        .json(json!({ "user_id": target.id }))
        .await
        .assert_bad_request();
    assert_eq!(global_roles(&target).await?, (false, true));
    Ok(())
}

#[laravel::test]
async fn demoting_the_last_admin_gets_400(app: Application) -> laravel::Result<()> {
    let admin = make_user("admin", Some("admin")).await?;
    for role in ["member", "manager"] {
        app.post(URL)
            .acting_as(&admin)
            .json(json!({ "user_id": admin.id, "role": role }))
            .await
            .assert_bad_request()
            .assert_json(json!({ "success": false, "message": messages::last_admin() }));
        assert_eq!(global_roles(&admin).await?, (true, false));
    }

    // With a second admin the same demotion succeeds.
    let other = make_user("admin2", Some("admin")).await?;
    app.post(URL)
        .acting_as(&other)
        .json(json!({ "user_id": admin.id, "role": "member" }))
        .await
        .assert_ok();
    assert_eq!(global_roles(&admin).await?, (false, false));
    Ok(())
}

#[laravel::test]
async fn manager_to_member_keeps_folder_roles(app: Application) -> laravel::Result<()> {
    let admin = make_user("admin", Some("admin")).await?;
    let target = make_user("quanly", Some("manager")).await?;
    let folder = create!(Folder {
        name: "Chia se",
        folder_id: None::<u64>,
    })
    .await?;
    let object = access_grants::Object::Folder(folder.id);
    access_grants::add(object, target.id, access_grants::Relation::Editor).await?;

    app.post(URL)
        .acting_as(&admin)
        .json(json!({ "user_id": target.id, "role": "member" }))
        .await
        .assert_ok()
        .assert_json(json!({ "success": true, "data": { "role": "member" } }));

    assert_eq!(global_roles(&target).await?, (false, false));
    assert!(
        access_grants::grant_of(object, target.id).await?.is_some(),
        "quyen tren thu muc phai con nguyen"
    );
    Ok(())
}

#[laravel::test]
async fn resending_same_role_changes_no_state(app: Application) -> laravel::Result<()> {
    let admin = make_user("admin", Some("admin")).await?;
    let target = make_user("quanly", Some("manager")).await?;

    for _ in 0..2 {
        app.post(URL)
            .acting_as(&admin)
            .json(json!({ "user_id": target.id, "role": "manager" }))
            .await
            .assert_ok();
        assert_eq!(global_roles(&target).await?, (false, true));
        assert_eq!(permissions::count_users_with_role("manager").await?, 1);
        assert_eq!(permissions::count_users_with_role("admin").await?, 1);
    }

    // Same for admin: still exactly one admin, no manager role added.
    app.post(URL)
        .acting_as(&admin)
        .json(json!({ "user_id": admin.id, "role": "admin" }))
        .await
        .assert_ok();
    assert_eq!(global_roles(&admin).await?, (true, false));
    assert_eq!(permissions::count_users_with_role("admin").await?, 1);
    Ok(())
}
