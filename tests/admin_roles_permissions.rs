use app::models::User;
use app::services::permissions;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn admin_roles_and_permissions_pages_require_admin(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let member = User::factory().create().await?;

    for path in ["/admin/roles", "/admin/permissions"] {
        app.get(path).await.assert_redirect();
        app.get(path).acting_as(&member).await.assert_redirect();
        app.get(path).acting_as(&admin).await.assert_ok();
    }
    Ok(())
}

#[laravel::test]
async fn non_admin_is_forbidden_from_roles_and_permissions_api(app: Application) -> laravel::Result<()> {
    let member = User::factory().create().await?;

    for path in [
        "/api/v1/admin/roles",
        "/api/v1/admin/roles/create",
        "/api/v1/admin/permissions",
        "/api/v1/admin/permissions/create",
    ] {
        app.post(path)
            .acting_as(&member)
            .json(json!({}))
            .await
            .assert_forbidden();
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
async fn folder_roles_keep_their_permissions(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let role_id = permissions::ensure_role("Folder.91.viewer").await?;
    let perm = permissions::ensure_permission("audit.read").await?;

    app.post("/api/v1/admin/roles/sync-permissions")
        .acting_as(&admin)
        .json(json!({ "id": role_id, "permission_ids": [perm] }))
        .await
        .assert_status(400);
    Ok(())
}

#[laravel::test]
async fn system_roles_can_still_be_given_permissions(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let role_id = permissions::ensure_role("manager").await?;
    let perm = permissions::ensure_permission("audit.read").await?;

    app.post("/api/v1/admin/roles/sync-permissions")
        .acting_as(&admin)
        .json(json!({ "id": role_id, "permission_ids": [perm, perm] }))
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn role_permission_ids_must_exist_and_not_be_folder_permissions(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let folder_perm = permissions::ensure_permission("Folder.91.read").await?;
    let perm = permissions::ensure_permission("audit.read").await?;
    let missing = perm + folder_perm + 1_000_000;

    for ids in [json!([missing]), json!([perm, folder_perm])] {
        app.post("/api/v1/admin/roles/create")
            .acting_as(&admin)
            .json(json!({ "name": "auditor", "permission_ids": ids }))
            .await
            .assert_status(400);
    }
    // A rejected create leaves no role behind.
    assert!(permissions::role_id_by_name("auditor").await?.is_none());

    let created = app
        .post("/api/v1/admin/roles/create")
        .acting_as(&admin)
        .json(json!({ "name": "auditor", "permission_ids": [perm] }))
        .await;
    created.assert_ok();
    let role_id = created.json()["data"]["id"].as_u64().expect("role id");

    app.post("/api/v1/admin/roles/sync-permissions")
        .acting_as(&admin)
        .json(json!({ "id": role_id, "permission_ids": [folder_perm] }))
        .await
        .assert_status(400);
    Ok(())
}

#[laravel::test]
async fn role_and_permission_changes_are_written_to_the_audit_log(app: Application) -> laravel::Result<()> {
    use app::services::activity_log::{ActivityFilter, ActivityLogService};

    let admin = User::factory().admin().create().await?;
    let created = app
        .post("/api/v1/admin/permissions/create")
        .acting_as(&admin)
        .json(json!({ "name": "audit.read" }))
        .await;
    created.assert_ok();
    let perm = created.json()["data"]["id"].as_u64().expect("permission id");

    let role = app
        .post("/api/v1/admin/roles/create")
        .acting_as(&admin)
        .json(json!({ "name": "auditor", "permission_ids": [perm] }))
        .await;
    role.assert_ok();
    let role_id = role.json()["data"]["id"].as_u64().expect("role id");
    for (path, body) in [
        (
            "/api/v1/admin/roles/sync-permissions",
            json!({ "id": role_id, "permission_ids": [] }),
        ),
        (
            "/api/v1/admin/roles/update",
            json!({ "id": role_id, "name": "reviewer" }),
        ),
        ("/api/v1/admin/roles/delete", json!({ "id": role_id })),
        (
            "/api/v1/admin/permissions/update",
            json!({ "id": perm, "name": "audit.view" }),
        ),
        ("/api/v1/admin/permissions/delete", json!({ "id": perm })),
    ] {
        app.post(path).acting_as(&admin).json(body).await.assert_ok();
    }

    let filter = ActivityFilter {
        actor_id: Some(admin.id),
        ..ActivityFilter::default()
    };
    let mut actions: Vec<String> = ActivityLogService::query(&filter, 1, 50)
        .await?
        .entries
        .into_iter()
        .map(|entry| entry.action)
        .collect();
    actions.sort();
    assert_eq!(
        actions,
        [
            "permission_created",
            "permission_deleted",
            "permission_renamed",
            "role_created",
            "role_deleted",
            "role_permissions_synced",
            "role_renamed",
        ]
    );
    Ok(())
}
