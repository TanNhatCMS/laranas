mod support;

use app::models::{Folder, User};
use app::services::permissions;
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

async fn post(app: &Application, user: &User, path: &str, body: Value) -> TestResponse {
    app.post(format!("/api/v1/admin/{path}"))
        .acting_as(user)
        .json(body)
        .await
}

#[laravel::test]
async fn admin_roles_and_permissions_pages_require_admin(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let (member, manager) = (
        User::factory().create().await?,
        User::factory().manager().create().await?,
    );

    for path in ["/admin/roles", "/admin/permissions"] {
        app.get(path).await.assert_redirect();
        app.get(path).acting_as(&member).await.assert_redirect();
        app.get(path).acting_as(&manager).await.assert_redirect();
        app.get(path).acting_as(&admin).await.assert_ok();
    }
    Ok(())
}

#[laravel::test]
async fn non_admin_is_forbidden_from_roles_and_permissions_api(app: Application) -> laravel::Result<()> {
    let (member, manager) = (
        User::factory().create().await?,
        User::factory().manager().create().await?,
    );

    for path in [
        "roles",
        "roles/create",
        "roles/update",
        "roles/sync-permissions",
        "roles/delete",
        "permissions",
        "permissions/create",
        "permissions/update",
        "permissions/delete",
    ] {
        for user in [&member, &manager] {
            post(&app, user, path, json!({})).await.assert_forbidden();
        }
    }
    Ok(())
}

#[laravel::test]
async fn admin_can_crud_permissions_and_protect_folder_permissions(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;

    let created = app
        .post("/api/v1/admin/permissions/create")
        .acting_as(&admin)
        .json(json!({ "name": "reports.view" }))
        .await;
    created.assert_ok();
    let perm_id = created.json()["data"]["id"].as_u64().expect("perm id");

    // Duplicate rejected.
    app.post("/api/v1/admin/permissions/create")
        .acting_as(&admin)
        .json(json!({ "name": "reports.view" }))
        .await
        .assert_bad_request();

    // Folder.* prefix rejected on create.
    app.post("/api/v1/admin/permissions/create")
        .acting_as(&admin)
        .json(json!({ "name": "Folder.99.read" }))
        .await
        .assert_bad_request();

    // Rename works.
    app.post("/api/v1/admin/permissions/update")
        .acting_as(&admin)
        .json(json!({ "id": perm_id, "name": "reports.export" }))
        .await
        .assert_ok();

    let list = app
        .post("/api/v1/admin/permissions")
        .acting_as(&admin)
        .json(json!({ "search": "reports" }))
        .await;
    list.assert_ok();
    let perms = list.json()["data"]["permissions"].as_array().unwrap().clone();
    assert_eq!(perms.len(), 1);
    assert_eq!(perms[0]["name"], "reports.export");

    // Folder.* permission cannot be renamed or deleted.
    let folder_perm_id = permissions::ensure_permission("Folder.1.read").await?;
    app.post("/api/v1/admin/permissions/update")
        .acting_as(&admin)
        .json(json!({ "id": folder_perm_id, "name": "hacked" }))
        .await
        .assert_bad_request();
    app.post("/api/v1/admin/permissions/delete")
        .acting_as(&admin)
        .json(json!({ "id": folder_perm_id }))
        .await
        .assert_bad_request();

    // Delete custom permission works.
    app.post("/api/v1/admin/permissions/delete")
        .acting_as(&admin)
        .json(json!({ "id": perm_id }))
        .await
        .assert_ok();
    assert!(permissions::permission_id_by_name("reports.export").await?.is_none());

    Ok(())
}

#[laravel::test]
async fn admin_can_crud_roles_and_sync_permissions(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let p1 = permissions::ensure_permission("audit.read").await?;
    let p2 = permissions::ensure_permission("audit.export").await?;

    let created = app
        .post("/api/v1/admin/roles/create")
        .acting_as(&admin)
        .json(json!({ "name": "auditor", "permission_ids": [p1] }))
        .await;
    created.assert_ok();
    let role_id = created.json()["data"]["id"].as_u64().expect("role id");

    // Sync permissions to [p2].
    app.post("/api/v1/admin/roles/sync-permissions")
        .acting_as(&admin)
        .json(json!({ "id": role_id, "permission_ids": [p2] }))
        .await
        .assert_ok();

    // Rename role.
    app.post("/api/v1/admin/roles/update")
        .acting_as(&admin)
        .json(json!({ "id": role_id, "name": "senior_auditor" }))
        .await
        .assert_ok();

    let list = app
        .post("/api/v1/admin/roles")
        .acting_as(&admin)
        .json(json!({ "search": "senior_auditor" }))
        .await;
    list.assert_ok();
    let roles = list.json()["data"]["roles"].as_array().unwrap().clone();
    assert_eq!(roles.len(), 1);
    assert_eq!(roles[0]["name"], "senior_auditor");
    let role_perms = roles[0]["permissions"].as_array().unwrap();
    assert_eq!(role_perms.len(), 1);
    assert_eq!(role_perms[0]["name"], "audit.export");

    // System role `admin` cannot be renamed or deleted.
    let admin_role_id = permissions::role_id_by_name("admin").await?.expect("admin role");
    app.post("/api/v1/admin/roles/update")
        .acting_as(&admin)
        .json(json!({ "id": admin_role_id, "name": "superadmin" }))
        .await
        .assert_bad_request();
    app.post("/api/v1/admin/roles/delete")
        .acting_as(&admin)
        .json(json!({ "id": admin_role_id }))
        .await
        .assert_bad_request();

    // Delete custom role works.
    app.post("/api/v1/admin/roles/delete")
        .acting_as(&admin)
        .json(json!({ "id": role_id }))
        .await
        .assert_ok();
    assert!(permissions::role_id_by_name("senior_auditor").await?.is_none());

    Ok(())
}

#[laravel::test]
async fn folder_access_cannot_be_changed_through_the_catalog(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let viewer = User::factory().create().await?;
    let home = support::root_folder().await?;
    let folder = Folder::factory().child_of(&home).authored(&admin).create().await?;
    folder.assign_roles_to_user(&viewer, "viewer").await?;
    let role = permissions::role_id_by_name(&format!("Folder.{}.viewer", folder.id))
        .await?
        .expect("viewer role");
    let delete = permissions::permission_id_by_name(&format!("Folder.{}.delete", folder.id))
        .await?
        .expect("delete permission");

    for ids in [json!([]), json!([delete])] {
        post(
            &app,
            &admin,
            "roles/sync-permissions",
            json!({ "id": role, "permission_ids": ids }),
        )
        .await
        .assert_bad_request();
    }
    post(&app, &admin, "roles/update", json!({ "id": role, "name": "renamed" }))
        .await
        .assert_bad_request();
    post(&app, &admin, "roles/delete", json!({ "id": role }))
        .await
        .assert_bad_request();
    let access = viewer.folder_permissions(folder.id).await?;
    assert_eq!((access.read, access.delete), (true, false));

    // No other role can carry a folder permission: its holders would not show up as members.
    let manager_role = permissions::role_id_by_name("manager").await?.expect("manager role");
    post(
        &app,
        &admin,
        "roles/sync-permissions",
        json!({ "id": manager_role, "permission_ids": [delete] }),
    )
    .await
    .assert_bad_request();
    post(
        &app,
        &admin,
        "roles/create",
        json!({ "name": "sneaky", "permission_ids": [delete] }),
    )
    .await
    .assert_bad_request();
    assert_eq!(permissions::role_id_by_name("sneaky").await?, None);
    Ok(())
}

#[laravel::test]
async fn a_rejected_role_request_writes_nothing(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let known = permissions::ensure_permission("audit.read").await?;
    for ids in [json!([known, 987_654_321]), json!([u64::MAX]), json!(["x"]), json!("x")] {
        post(
            &app,
            &admin,
            "roles/create",
            json!({ "name": "auditor", "permission_ids": ids }),
        )
        .await
        .assert_bad_request();
    }
    assert_eq!(permissions::role_id_by_name("auditor").await?, None);

    for name in [
        "admin",
        "Manager",
        "member",
        "Folder.1.admin",
        "team.5",
        "a\u{0}b",
        " ",
        &"x".repeat(126),
    ] {
        post(&app, &admin, "roles/create", json!({ "name": name }))
            .await
            .assert_bad_request();
    }
    for path in [
        "roles/update",
        "roles/delete",
        "permissions/update",
        "permissions/delete",
    ] {
        post(&app, &admin, path, json!({ "id": u64::MAX, "name": "auditor" }))
            .await
            .assert_bad_request();
    }
    // The limit counts characters, not bytes.
    post(&app, &admin, "roles/create", json!({ "name": "ế".repeat(125) }))
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn a_taken_name_is_a_client_error(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    for kind in ["roles", "permissions"] {
        let first = post(&app, &admin, &format!("{kind}/create"), json!({ "name": "first" })).await;
        first.assert_ok();
        post(&app, &admin, &format!("{kind}/create"), json!({ "name": "second" }))
            .await
            .assert_ok();
        post(&app, &admin, &format!("{kind}/create"), json!({ "name": "first" }))
            .await
            .assert_bad_request();
        let id = first.json()["data"]["id"].as_u64().expect("id");
        post(
            &app,
            &admin,
            &format!("{kind}/update"),
            json!({ "id": id, "name": "second" }),
        )
        .await
        .assert_bad_request();
        post(
            &app,
            &admin,
            &format!("{kind}/update"),
            json!({ "id": id, "name": "first" }),
        )
        .await
        .assert_ok();
    }
    Ok(())
}

#[laravel::test]
async fn lists_are_filtered_and_paged_on_the_server(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    for name in ["Folder.7.viewer", "a_b", "axb", "Đội Kiểm Toán"] {
        permissions::ensure_role(name).await?;
        permissions::ensure_permission(name).await?;
    }
    let listed = async |path: &str, body: Value| -> (Vec<String>, u64) {
        let response = post(&app, &admin, path, body).await;
        response.assert_ok();
        let data = response.json()["data"].clone();
        let rows = data[path].as_array().expect("rows").clone();
        (
            rows.iter()
                .map(|r| r["name"].as_str().expect("name").to_string())
                .collect(),
            data["total"].as_u64().expect("total"),
        )
    };
    for path in ["roles", "permissions"] {
        assert_eq!(listed(path, json!({ "search": "A_B" })).await.0, ["a_b"]);
        assert_eq!(
            listed(path, json!({ "search": "Kiểm Toán" })).await.0,
            ["Đội Kiểm Toán"]
        );
        assert_eq!(listed(path, json!({ "kind": "folder" })).await.0, ["Folder.7.viewer"]);
        let (names, total) = listed(path, json!({ "kind": "custom", "per_page": 2, "page": 2 })).await;
        assert_eq!((names, total), (vec!["Đội Kiểm Toán".to_string()], 3));
        for body in [json!({ "kind": "other" }), json!({ "search": "a\u{0}b" })] {
            post(&app, &admin, path, body).await.assert_bad_request();
        }
    }
    assert_eq!(listed("roles", json!({ "kind": "system" })).await.1, 2);
    Ok(())
}

#[laravel::test]
async fn every_change_is_logged_and_deleting_a_role_unassigns_it(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let holder = User::factory().create().await?;
    let created = post(&app, &admin, "permissions/create", json!({ "name": "audit.read" })).await;
    let permission = created.json()["data"]["id"].as_u64().expect("permission id");
    let created = post(&app, &admin, "roles/create", json!({ "name": "auditor" })).await;
    let role = created.json()["data"]["id"].as_u64().expect("role id");
    permissions::assign_role(holder.id, "auditor").await?;

    let sync = json!({ "id": role, "permission_ids": [permission] });
    post(&app, &admin, "roles/sync-permissions", sync.clone())
        .await
        .assert_ok();
    // Saving the same list again is not a change.
    post(&app, &admin, "roles/sync-permissions", sync).await.assert_ok();
    assert!(permissions::has_permission(holder.id, "audit.read").await?);
    for (path, body) in [
        ("roles/update", json!({ "id": role, "name": "reviewer" })),
        ("permissions/update", json!({ "id": permission, "name": "audit.view" })),
        ("roles/delete", json!({ "id": role })),
        ("permissions/delete", json!({ "id": permission })),
    ] {
        post(&app, &admin, path, body).await.assert_ok();
    }
    assert!(permissions::role_names(holder.id).await?.is_empty());

    let causer = admin.id.to_string();
    let events: Vec<String> = db::query!("SELECT event FROM activity_log WHERE causer_id = {causer} ORDER BY id")
        .select()
        .await?
        .iter()
        .map(|row| row.try_get("event"))
        .collect::<laravel::Result<_>>()?;
    assert_eq!(
        events,
        [
            "permission_created",
            "role_created",
            "role_permissions_changed",
            "role_renamed",
            "permission_renamed",
            "role_deleted",
            "permission_deleted",
        ]
    );
    Ok(())
}
