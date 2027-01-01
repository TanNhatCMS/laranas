//! Quyền hệ thống: danh mục, vai trò, gán cho người dùng và việc máy chủ thực sự kiểm tra quyền.
use std::collections::HashSet;

use app::models::{Folder, User};
use app::services::system_permissions::{
    self, AUDIT_VIEW, CATALOG, DISKS_VIEW, DRIVES_VIEW, HEALTH_VIEW, LOGINS_VIEW, MAINTENANCE_VIEW, REDIRECTS_MANAGE,
    REDIRECTS_VIEW, USERS_MANAGE, USERS_VIEW,
};
use app::services::{activity_log, permissions};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

mod support;

/// Người dùng thường có đúng các quyền hệ thống `names`, qua một vai trò tùy chỉnh.
async fn holder(role: &str, names: &[&str]) -> laravel::Result<User> {
    let role_id = permissions::ensure_role(role).await?;
    permissions::sync_role_permissions(role_id, &permission_ids(names).await?).await?;
    let user = User::factory().member().create().await?;
    permissions::change_user_access(
        user.id,
        &permissions::UserAccessChange {
            add_roles: vec![role_id],
            ..Default::default()
        },
    )
    .await?;
    Ok(user)
}

async fn permission_ids(names: &[&str]) -> laravel::Result<Vec<u64>> {
    let mut ids = Vec::new();
    for name in names {
        ids.push(permissions::ensure_permission(name).await?);
    }
    Ok(ids)
}

#[laravel::test]
async fn roles_and_permissions_stay_with_admins(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let every: Vec<&str> = CATALOG.iter().map(|permission| permission.name).collect();
    let holder = holder("everything", &every).await?;

    for path in ["/admin/roles", "/admin/permissions"] {
        app.get(path).await.assert_redirect();
        app.get(path).acting_as(&holder).await.assert_redirect();
        app.get(path).acting_as(&admin).await.assert_ok();
    }
    // Người có mọi quyền trong danh mục vẫn không tự nâng quyền và không đụng được ổ đĩa.
    for path in [
        "/api/v1/admin/roles",
        "/api/v1/admin/roles/create",
        "/api/v1/admin/roles/sync-permissions",
        "/api/v1/admin/permissions",
        "/api/v1/admin/permissions/delete",
        "/api/v1/admin/users/access",
        "/api/v1/admin/users/access/update",
        "/api/v1/admin/users/set-role",
        "/api/v1/admin/disk-sources",
        "/api/v1/admin/disks/create",
        "/api/v1/admin/disks/update",
        "/api/v1/admin/disks/delete",
    ] {
        app.post(path)
            .acting_as(&holder)
            .json(json!({ "user_id": holder.id, "role": "admin" }))
            .await
            .assert_forbidden();
    }
    Ok(())
}

#[laravel::test]
async fn the_catalog_lists_system_permissions_only(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let folder_permission = permissions::ensure_permission("Folder.91.read").await?;
    let leftover = permissions::ensure_permission("reports.view").await?;

    let list = app
        .post("/api/v1/admin/permissions")
        .acting_as(&admin)
        .json(json!({}))
        .await;
    list.assert_ok();
    let rows = list.json()["data"]["permissions"].as_array().unwrap().clone();
    let names: Vec<&str> = rows.iter().map(|row| row["name"].as_str().unwrap()).collect();
    let mut expected: Vec<&str> = CATALOG.iter().map(|permission| permission.name).collect();
    expected.push("reports.view");
    assert_eq!(names, expected);
    assert_eq!(rows[0]["label"], CATALOG[0].label);
    assert_eq!(rows.last().unwrap()["in_catalog"], false);

    // Chỉ quyền cũ không còn trong danh mục mới xóa được.
    let known = permissions::ensure_permission(AUDIT_VIEW).await?;
    for (id, status) in [(folder_permission, 400), (known, 400), (leftover, 200)] {
        app.post("/api/v1/admin/permissions/delete")
            .acting_as(&admin)
            .json(json!({ "id": id }))
            .await
            .assert_status(status);
    }
    assert!(permissions::permission_id_by_name("reports.view").await?.is_none());
    assert!(permissions::permission_id_by_name(AUDIT_VIEW).await?.is_some());
    Ok(())
}

#[laravel::test]
async fn admin_can_crud_roles_and_sync_permissions(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    permissions::ensure_role("Folder.91.viewer").await?;
    let ids = permission_ids(&[AUDIT_VIEW, LOGINS_VIEW]).await?;

    let created = app
        .post("/api/v1/admin/roles/create")
        .acting_as(&admin)
        .json(json!({ "name": "auditor", "permission_ids": [ids[0]] }))
        .await;
    created.assert_ok();
    let role_id = created.json()["data"]["id"].as_u64().expect("role id");

    app.post("/api/v1/admin/roles/sync-permissions")
        .acting_as(&admin)
        .json(json!({ "id": role_id, "permission_ids": [ids[1], ids[1]] }))
        .await
        .assert_ok();
    app.post("/api/v1/admin/roles/update")
        .acting_as(&admin)
        .json(json!({ "id": role_id, "name": "senior_auditor" }))
        .await
        .assert_ok();

    let list = app.post("/api/v1/admin/roles").acting_as(&admin).json(json!({})).await;
    list.assert_ok();
    let roles = list.json()["data"]["roles"].as_array().unwrap().clone();
    assert!(
        roles
            .iter()
            .all(|role| !role["name"].as_str().unwrap().starts_with("Folder."))
    );
    let role = roles
        .iter()
        .find(|role| role["name"] == "senior_auditor")
        .expect("custom role");
    assert_eq!(role["permissions"].as_array().unwrap().len(), 1);
    assert_eq!(role["permissions"][0]["name"], LOGINS_VIEW);

    let admin_role_id = permissions::role_id_by_name("admin").await?.expect("admin role");
    for (path, body) in [
        (
            "/api/v1/admin/roles/update",
            json!({ "id": admin_role_id, "name": "superadmin" }),
        ),
        ("/api/v1/admin/roles/delete", json!({ "id": admin_role_id })),
        (
            "/api/v1/admin/roles/sync-permissions",
            json!({ "id": admin_role_id, "permission_ids": [] }),
        ),
    ] {
        app.post(path).acting_as(&admin).json(body).await.assert_bad_request();
    }

    app.post("/api/v1/admin/roles/delete")
        .acting_as(&admin)
        .json(json!({ "id": role_id }))
        .await
        .assert_ok();
    assert!(permissions::role_id_by_name("senior_auditor").await?.is_none());
    Ok(())
}

#[laravel::test]
async fn roles_only_take_permissions_from_the_catalog(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let folder_role = permissions::ensure_role("Folder.91.viewer").await?;
    let folder_perm = permissions::ensure_permission("Folder.91.read").await?;
    let unknown = permissions::ensure_permission("reports.view").await?;
    let perm = permissions::ensure_permission(AUDIT_VIEW).await?;
    let missing = perm + folder_perm + unknown + 1_000_000;

    for ids in [json!([missing]), json!([perm, folder_perm]), json!([unknown])] {
        app.post("/api/v1/admin/roles/create")
            .acting_as(&admin)
            .json(json!({ "name": "auditor", "permission_ids": ids }))
            .await
            .assert_bad_request();
    }
    // A rejected create leaves no role behind.
    assert!(permissions::role_id_by_name("auditor").await?.is_none());

    app.post("/api/v1/admin/roles/sync-permissions")
        .acting_as(&admin)
        .json(json!({ "id": folder_role, "permission_ids": [perm] }))
        .await
        .assert_bad_request();
    Ok(())
}

#[laravel::test]
async fn a_permission_given_to_the_manager_role_reaches_managers(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let manager = User::factory().manager().create().await?;
    app.get("/admin/audit-log").acting_as(&manager).await.assert_redirect();

    let role_id = permissions::role_id_by_name("manager").await?.expect("manager role");
    app.post("/api/v1/admin/roles/sync-permissions")
        .acting_as(&admin)
        .json(json!({ "id": role_id, "permission_ids": permission_ids(&[AUDIT_VIEW]).await? }))
        .await
        .assert_ok();
    app.get("/admin/audit-log").acting_as(&manager).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn each_page_opens_with_its_own_permission_only(app: Application) -> laravel::Result<()> {
    let pages = [
        ("/admin/users", USERS_VIEW),
        ("/admin/shared-drives", DRIVES_VIEW),
        ("/admin/disks", DISKS_VIEW),
        ("/admin/audit-log", AUDIT_VIEW),
        ("/admin/login-attempts", LOGINS_VIEW),
        ("/admin/maintenance", MAINTENANCE_VIEW),
        ("/admin/redirect-rules", REDIRECTS_VIEW),
        ("/admin/health", HEALTH_VIEW),
    ];
    for (index, (_, permission)) in pages.iter().enumerate() {
        let user = holder(&format!("role_{index}"), &[permission]).await?;
        for (path, needed) in pages {
            let response = app.get(path).acting_as(&user).await;
            if needed == *permission {
                response.assert_ok();
            } else {
                response.assert_redirect();
            }
        }
        app.get("/admin/dashboard").acting_as(&user).await.assert_redirect();
    }
    Ok(())
}

#[laravel::test]
async fn apis_check_the_permission_and_manage_includes_view(app: Application) -> laravel::Result<()> {
    let viewer = holder("redirect_viewer", &[REDIRECTS_VIEW]).await?;
    let editor = holder("redirect_editor", &[REDIRECTS_MANAGE]).await?;
    let rule = json!({ "from": "/cu", "to": "/my-drive", "status": 302 });

    for user in [&viewer, &editor] {
        app.get("/api/v1/admin/redirect-rules")
            .acting_as(user)
            .await
            .assert_ok();
        app.post("/api/v1/admin/audit-log")
            .acting_as(user)
            .json(json!({}))
            .await
            .assert_forbidden();
        app.get("/api/v1/admin/users").acting_as(user).await.assert_forbidden();
    }
    app.post("/api/v1/admin/redirect-rules/create")
        .acting_as(&viewer)
        .json(rule.clone())
        .await
        .assert_forbidden();
    let created = app
        .post("/api/v1/admin/redirect-rules/create")
        .acting_as(&editor)
        .json(rule)
        .await;
    assert_eq!(created.json()["success"], true);

    let auditor = holder("auditor", &[AUDIT_VIEW]).await?;
    app.post("/api/v1/admin/audit-log")
        .acting_as(&auditor)
        .json(json!({}))
        .await
        .assert_ok();
    let disk_viewer = holder("disk_viewer", &[DISKS_VIEW]).await?;
    app.post("/api/v1/admin/disks")
        .acting_as(&disk_viewer)
        .json(json!({}))
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn account_managers_cannot_touch_privileged_accounts(app: Application) -> laravel::Result<()> {
    let actor = holder("support", &[USERS_MANAGE]).await?;
    let member = User::factory().member().create().await?;
    let drive_admin = User::factory().member().create().await?;
    support::shared_drive(&drive_admin, "Nhóm").await?;
    let targets = [
        (User::factory().admin().create().await?, 403),
        (User::factory().manager().create().await?, 403),
        (holder("auditor", &[AUDIT_VIEW]).await?, 403),
        (drive_admin, 403),
        (member.clone(), 200),
    ];
    for (target, status) in &targets {
        for (path, body) in [
            (
                "/api/v1/admin/edit-user",
                json!({ "id": target.id, "name": "Tên mới", "username": target.username, "password": "mat-khau-moi" }),
            ),
            (
                "/api/v1/admin/users/lock",
                json!({ "user_id": target.id, "locked": true }),
            ),
            (
                "/api/v1/admin/quota/set",
                json!({ "user_id": target.id, "quota_bytes": 1024 }),
            ),
            ("/api/v1/admin/delete-user", json!({ "id": target.id })),
        ] {
            app.post(path).acting_as(&actor).json(body).await.assert_status(*status);
        }
    }
    assert!(User::find(member.id).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn admin_assigns_custom_roles_and_extra_permissions(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let user = User::factory().manager().create().await?;
    let folder = Folder::factory().root().create().await?;
    let folder_role = format!("Folder.{}.editor", folder.id);
    let folder_role_id = permissions::ensure_role(&folder_role).await?;
    permissions::assign_role(user.id, &folder_role).await?;
    let auditor = permissions::ensure_role("auditor").await?;
    permissions::sync_role_permissions(auditor, &permission_ids(&[AUDIT_VIEW]).await?).await?;
    let health = permissions::ensure_permission(HEALTH_VIEW).await?;
    let folder_perm = permissions::ensure_permission("Folder.91.read").await?;

    let assign = |roles: Value, extra: Value| {
        app.post("/api/v1/admin/users/access/update")
            .acting_as(&admin)
            .json(json!({ "user_id": user.id, "role_ids": roles, "permission_ids": extra }))
    };
    assign(json!([auditor]), json!([health])).await.assert_ok();
    let shown = app
        .post("/api/v1/admin/users/access")
        .acting_as(&admin)
        .json(json!({ "user_id": user.id }))
        .await;
    assert_eq!(shown.json()["data"]["role_ids"], json!([auditor]));
    assert_eq!(shown.json()["data"]["permission_ids"], json!([health]));
    assert!(system_permissions::allows(user.id, AUDIT_VIEW).await?);
    assert!(system_permissions::allows(user.id, HEALTH_VIEW).await?);
    assert!(!system_permissions::allows(user.id, USERS_VIEW).await?);

    // Vai trò toàn cục, vai trò thư mục và quyền ngoài danh mục không gán được ở đây.
    let admin_role = permissions::role_id_by_name("admin").await?.expect("admin role");
    for (roles, extra) in [
        (json!([admin_role]), json!([])),
        (json!([folder_role_id]), json!([])),
        (json!([]), json!([folder_perm])),
        (Value::Null, json!([])),
    ] {
        assign(roles, extra).await.assert_bad_request();
    }
    assert!(system_permissions::allows(user.id, AUDIT_VIEW).await?);

    // Danh sách người dùng cho thấy vai trò tùy chỉnh và lọc được theo vai trò.
    let listed = app
        .get(format!("/api/v1/admin/users?role_id={auditor}"))
        .acting_as(&admin)
        .await;
    let rows = listed.json()["data"]["users"]["data"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], user.id);
    assert_eq!(rows[0]["extra_roles"], json!([{ "id": auditor, "name": "auditor" }]));

    // Gỡ hết quyền hệ thống không đụng tới vai trò toàn cục và vai trò thư mục.
    assign(json!([]), json!([])).await.assert_ok();
    assert!(!system_permissions::allows(user.id, AUDIT_VIEW).await?);
    assert!(permissions::has_role(user.id, "manager").await?);
    assert!(permissions::has_role(user.id, &folder_role).await?);
    let empty = app
        .get(format!("/api/v1/admin/users?role_id={auditor}"))
        .acting_as(&admin)
        .await;
    assert_eq!(empty.json()["data"]["users"]["data"], json!([]));
    Ok(())
}

#[laravel::test]
async fn role_and_access_changes_are_written_to_the_audit_log(app: Application) -> laravel::Result<()> {
    use activity_log::{ActivityFilter, ActivityLogService};

    let admin = User::factory().admin().create().await?;
    let member = User::factory().member().create().await?;
    let perm = permissions::ensure_permission(AUDIT_VIEW).await?;
    let leftover = permissions::ensure_permission("reports.view").await?;

    let role = app
        .post("/api/v1/admin/roles/create")
        .acting_as(&admin)
        .json(json!({ "name": "auditor", "permission_ids": [perm] }))
        .await;
    role.assert_ok();
    let role_id = role.json()["data"]["id"].as_u64().expect("role id");
    for (path, body) in [
        (
            "/api/v1/admin/users/access/update",
            json!({ "user_id": member.id, "role_ids": [role_id], "permission_ids": [] }),
        ),
        (
            "/api/v1/admin/roles/sync-permissions",
            json!({ "id": role_id, "permission_ids": [] }),
        ),
        (
            "/api/v1/admin/roles/update",
            json!({ "id": role_id, "name": "reviewer" }),
        ),
        ("/api/v1/admin/roles/delete", json!({ "id": role_id })),
        ("/api/v1/admin/permissions/delete", json!({ "id": leftover })),
    ] {
        app.post(path).acting_as(&admin).json(body).await.assert_ok();
    }

    let filter = ActivityFilter {
        actor_id: Some(admin.id),
        ..ActivityFilter::default()
    };
    let actions: HashSet<String> = ActivityLogService::query(&filter, 1, 50)
        .await?
        .entries
        .into_iter()
        .map(|entry| entry.action)
        .collect();
    let expected = [
        "permission_deleted",
        "role_created",
        "role_deleted",
        "role_permissions_synced",
        "role_renamed",
        "user_access_changed",
    ];
    assert_eq!(actions, expected.map(String::from).into());
    Ok(())
}
