//! "Nhóm của tôi" (docs/ke-hoach-nhom-quan-ly.md, part 2): a manager's drives, their members and the
//! members' accounts.

mod support;

use app::models::{File, Folder, User};
use app::services::jwt;
use app::services::shared_drives::{SharedDrive, SharedDriveService};
use laravel::db::{self, col};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const PASSWORD: &str = "password";

struct Team {
    admin: User,
    manager: User,
    editor: User,
    outsider: User,
    mine: SharedDrive,
    other: SharedDrive,
}

/// `mine` has `manager` as drive admin and `editor`; `other` has only `outsider`.
async fn team() -> laravel::Result<Team> {
    support::root_folder().await?;
    let admin = User::factory().admin().create().await?;
    let manager = User::factory().manager().create().await?;
    let editor = User::factory().member().with_password(PASSWORD).create().await?;
    let outsider = User::factory().member().create().await?;
    let mine = support::shared_drive(&admin, "Mine").await?;
    let other = support::shared_drive(&admin, "Other").await?;
    join(&mine, &manager, "admin").await?;
    join(&mine, &editor, "editor").await?;
    join(&other, &outsider, "editor").await?;
    Ok(Team {
        admin,
        manager,
        editor,
        outsider,
        mine,
        other,
    })
}

async fn join(drive: &SharedDrive, user: &User, role: &str) -> laravel::Result<()> {
    SharedDriveService::add_member(drive.id, user.id, role)
        .await
        .map_err(|e| laravel::Error::msg(format!("add_member: {e:?}")))
}

async fn role_in(drive: &SharedDrive, user: &User) -> laravel::Result<Option<&'static str>> {
    let root = Folder::find_or_fail(drive.root_folder_id).await?;
    SharedDriveService::member_role(&root, user).await
}

async fn send(app: &Application, user: &User, path: &str, body: Value) -> TestResponse {
    app.post(format!("/api/v1/manager{path}"))
        .acting_as(user)
        .json(body)
        .await
}

async fn log_of(action: &str, subject_id: u64) -> laravel::Result<Vec<String>> {
    let subject = subject_id.to_string();
    db::query!(
        "SELECT CAST(properties AS TEXT) AS p FROM activity_log \
         WHERE description = {action} AND subject_id = {subject} ORDER BY id"
    )
    .select()
    .await?
    .iter()
    .map(|row| row.try_get::<String>("p"))
    .collect()
}

#[laravel::test]
async fn a_manager_lists_only_their_drives_and_members(app: Application) -> laravel::Result<()> {
    let t = team().await?;
    let json: Value = send(&app, &t.manager, "/drives", json!({})).await.assert_ok().json();
    let drives = json["data"]["drives"].as_array().expect("drives").clone();
    assert_eq!(drives.len(), 1);
    assert_eq!(drives[0]["id"], json!(t.mine.id));

    let json: Value = send(&app, &t.manager, "/drives/members", json!({ "drive_id": t.mine.id }))
        .await
        .assert_ok()
        .json();
    let members = json["data"]["members"].as_array().expect("members").clone();
    let row = |user: &User| members.iter().find(|m| m["id"] == json!(user.id)).expect("member");
    assert_eq!(row(&t.editor)["role"], "editor");
    assert_eq!(row(&t.editor)["can_manage"], true);
    assert_eq!(row(&t.manager)["role"], "admin");
    assert_eq!(row(&t.manager)["can_manage"], false);

    // Another team's drive reads exactly like a drive that does not exist.
    let foreign = send(&app, &t.manager, "/drives/members", json!({ "drive_id": t.other.id })).await;
    let missing = send(&app, &t.manager, "/drives/members", json!({ "drive_id": 999_999_999 })).await;
    foreign.assert_not_found();
    missing.assert_not_found();
    assert_eq!(foreign.json(), missing.json());

    let json: Value = send(&app, &t.admin, "/drives", json!({})).await.assert_ok().json();
    let seen: Vec<&Value> = json["data"]["drives"]
        .as_array()
        .expect("drives")
        .iter()
        .map(|d| &d["id"])
        .collect();
    assert!(seen.contains(&&json!(t.mine.id)) && seen.contains(&&json!(t.other.id)));
    Ok(())
}

#[laravel::test]
async fn members_and_guests_are_refused(app: Application) -> laravel::Result<()> {
    let t = team().await?;
    // A drive admin without the global manager role has no access either.
    join(&t.other, &t.editor, "admin").await?;
    for path in [
        "/drives",
        "/drives/members",
        "/drives/members/update",
        "/drives/members/delete",
        "/accounts/create",
        "/accounts/update",
        "/accounts/lock",
    ] {
        send(
            &app,
            &t.editor,
            path,
            json!({ "drive_id": t.other.id, "user_id": t.outsider.id }),
        )
        .await
        .assert_forbidden();
    }
    app.post("/api/v1/manager/drives")
        .json(json!({}))
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn a_manager_changes_and_removes_members(app: Application) -> laravel::Result<()> {
    let t = team().await?;
    let root = Folder::find_or_fail(t.mine.root_folder_id).await?;
    let file = File::factory()
        .for_(File::folder, &root)
        .for_(File::user, &t.editor)
        .create()
        .await?;
    let member = json!({ "drive_id": t.mine.id, "user_id": t.editor.id });
    let with_role = |role: &str| json!({ "drive_id": t.mine.id, "user_id": t.editor.id, "role": role });

    for role in ["viewer", "viewer"] {
        send(&app, &t.manager, "/drives/members/update", with_role(role))
            .await
            .assert_ok();
    }
    assert_eq!(role_in(&t.mine, &t.editor).await?, Some("viewer"));
    // The second, unchanged call is not logged.
    let log = log_of("drive_member_role_changed", root.id).await?;
    assert_eq!(log.len(), 1);
    assert!(log[0].contains("editor") && log[0].contains("viewer"), "{log:?}");

    for role in ["admin", "owner"] {
        send(&app, &t.manager, "/drives/members/update", with_role(role))
            .await
            .assert_bad_request();
    }
    send(&app, &t.manager, "/drives/members/update", member.clone())
        .await
        .assert_bad_request();
    assert_eq!(role_in(&t.mine, &t.editor).await?, Some("viewer"));

    send(&app, &t.manager, "/drives/members/delete", member.clone())
        .await
        .assert_ok();
    assert_eq!(role_in(&t.mine, &t.editor).await?, None);
    assert_eq!(log_of("drive_member_removed", root.id).await?.len(), 1);
    app.assert_model_exists(&file).await;
    app.assert_model_exists(&t.editor).await;
    send(&app, &t.manager, "/drives/members/delete", member)
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn drive_admins_and_outsiders_cannot_be_changed(app: Application) -> laravel::Result<()> {
    let t = team().await?;
    for (target, status) in [(&t.manager, 403), (&t.admin, 403), (&t.outsider, 404)] {
        let body = json!({ "drive_id": t.mine.id, "user_id": target.id, "role": "viewer" });
        send(&app, &t.manager, "/drives/members/update", body.clone())
            .await
            .assert_status(status);
        send(&app, &t.manager, "/drives/members/delete", body)
            .await
            .assert_status(status);
    }
    let foreign = json!({ "drive_id": t.other.id, "user_id": t.outsider.id, "role": "viewer" });
    send(&app, &t.manager, "/drives/members/update", foreign.clone())
        .await
        .assert_not_found();
    send(&app, &t.manager, "/drives/members/delete", foreign)
        .await
        .assert_not_found();
    assert_eq!(role_in(&t.mine, &t.manager).await?, Some("admin"));
    assert_eq!(role_in(&t.other, &t.outsider).await?, Some("editor"));
    Ok(())
}

#[laravel::test]
async fn a_manager_creates_a_member_account_in_their_drive(app: Application) -> laravel::Result<()> {
    let t = team().await?;
    let account = |drive: &SharedDrive, username: &str, role: &str| json!({ "drive_id": drive.id, "name": "Người Mới", "username": username, "password": PASSWORD, "role": role });
    send(
        &app,
        &t.manager,
        "/accounts/create",
        account(&t.other, "newcomer", "editor"),
    )
    .await
    .assert_not_found();
    send(
        &app,
        &t.manager,
        "/accounts/create",
        account(&t.mine, "newcomer", "admin"),
    )
    .await
    .assert_bad_request();
    send(
        &app,
        &t.manager,
        "/accounts/create",
        account(&t.mine, &t.editor.username, "editor"),
    )
    .await
    .assert_bad_request();
    app.assert_database_missing("users", json!({ "username": "newcomer" }))
        .await;

    send(
        &app,
        &t.manager,
        "/accounts/create",
        account(&t.mine, "newcomer", "editor"),
    )
    .await
    .assert_ok();
    let created = User::query()
        .filter(User::username.eq("newcomer"))
        .first()
        .await?
        .expect("account");
    assert_eq!(role_in(&t.mine, &created).await?, Some("editor"));
    assert!(!created.has_role("admin").await? && !created.has_role("manager").await?);
    let log = log_of("account_created", created.id).await?;
    assert_eq!(log.len(), 1);
    assert!(!log[0].contains(PASSWORD), "{log:?}");
    app.post("/api/v1/auth/login")
        .json(json!({ "username": "newcomer", "password": PASSWORD }))
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn resetting_a_password_signs_the_member_out(app: Application) -> laravel::Result<()> {
    let t = team().await?;
    let login: Value = app
        .post("/api/v1/auth/login")
        .json(json!({ "username": t.editor.username, "password": PASSWORD, "remember": true }))
        .await
        .assert_ok()
        .json();

    let body = json!({ "user_id": t.editor.id, "name": "Tên Khác", "password": "changed-1" });
    send(&app, &t.manager, "/accounts/update", body).await.assert_ok();

    let fresh = User::find_or_fail(t.editor.id).await?;
    assert_eq!(fresh.name, "Tên Khác");
    assert!(fresh.remember_token.is_none());
    app.post("/api/v1/auth/refresh")
        .json(json!({ "refresh_token": login["refresh_token"] }))
        .await
        .assert_unauthorized();
    let sessions = db::table("sessions")
        .filter(col("user_id").eq(t.editor.id))
        .count()
        .await?;
    assert_eq!(sessions, 0);
    for (password, status) in [(PASSWORD, 401), ("changed-1", 200)] {
        app.post("/api/v1/auth/login")
            .json(json!({ "username": t.editor.username, "password": password }))
            .await
            .assert_status(status);
    }
    let log = log_of("account_updated", t.editor.id).await?;
    assert_eq!(log.len(), 1);
    assert!(
        log[0].contains("password_reset") && !log[0].contains("changed-1"),
        "{log:?}"
    );

    for body in [
        json!({ "user_id": t.editor.id }),
        json!({ "user_id": t.editor.id, "password": "" }),
        json!({ "user_id": t.editor.id, "name": "Tên Mới", "password": 12345 }),
    ] {
        send(&app, &t.manager, "/accounts/update", body)
            .await
            .assert_bad_request();
    }
    Ok(())
}

#[laravel::test]
async fn a_locked_member_stays_in_the_drive_until_unlocked(app: Application) -> laravel::Result<()> {
    let t = team().await?;
    jwt::store_refresh_token("hash", t.editor.id, "sid", jwt::now_epoch() + 600).await?;
    let lock = |locked: bool| json!({ "user_id": t.editor.id, "locked": locked });
    send(&app, &t.manager, "/accounts/lock", lock(true)).await.assert_ok();
    assert!(User::find_or_fail(t.editor.id).await?.is_disabled());
    let open = db::table("refresh_tokens")
        .filter(col("user_id").eq(t.editor.id) & col("revoked_at").is_null())
        .count()
        .await?;
    assert_eq!(open, 0);

    let member = json!({ "drive_id": t.mine.id, "user_id": t.editor.id });
    send(&app, &t.manager, "/drives/members/delete", member)
        .await
        .assert_bad_request();
    assert_eq!(role_in(&t.mine, &t.editor).await?, Some("editor"));

    send(&app, &t.manager, "/accounts/lock", lock(false)).await.assert_ok();
    assert!(!User::find_or_fail(t.editor.id).await?.is_disabled());
    assert_eq!(log_of("user_locked", t.editor.id).await?.len(), 1);
    assert_eq!(log_of("user_unlocked", t.editor.id).await?.len(), 1);
    Ok(())
}

#[laravel::test]
async fn protected_and_foreign_accounts_cannot_be_taken_over(app: Application) -> laravel::Result<()> {
    let t = team().await?;
    let peer = User::factory().manager().create().await?;
    join(&t.mine, &peer, "viewer").await?;
    // A plain member of this drive who administers another one.
    let other_admin = User::factory().member().create().await?;
    join(&t.mine, &other_admin, "viewer").await?;
    join(&t.other, &other_admin, "admin").await?;
    // Access to a subfolder only is not membership.
    let root = Folder::find_or_fail(t.mine.root_folder_id).await?;
    let sub = Folder::factory().child_of(&root).create().await?;
    let guest = User::factory().member().create().await?;
    sub.assign_roles_to_user(&guest, "editor").await?;
    let removed = User::factory().member().create().await?;
    join(&t.mine, &removed, "viewer").await?;
    send(
        &app,
        &t.manager,
        "/drives/members/delete",
        json!({ "drive_id": t.mine.id, "user_id": removed.id }),
    )
    .await
    .assert_ok();

    for (who, target, status) in [
        ("self", &t.manager, 403),
        ("global admin", &t.admin, 403),
        ("global manager", &peer, 403),
        ("admin of another drive", &other_admin, 403),
        ("outsider", &t.outsider, 404),
        ("subfolder guest", &guest, 404),
        ("removed member", &removed, 404),
    ] {
        for (path, body) in [
            (
                "/accounts/update",
                json!({ "user_id": target.id, "password": "stolen-1" }),
            ),
            ("/accounts/lock", json!({ "user_id": target.id, "locked": true })),
        ] {
            let got = send(&app, &t.manager, path, body).await.status().as_u16();
            assert_eq!(got, status, "{who} {path}");
        }
        let fresh = User::find_or_fail(target.id).await?;
        assert!(
            fresh.password == target.password && !fresh.is_disabled(),
            "{who} changed"
        );
    }
    Ok(())
}

#[laravel::test]
async fn admin_member_changes_are_logged(app: Application) -> laravel::Result<()> {
    let t = team().await?;
    let body = json!({ "drive_id": t.mine.id, "user_id": t.outsider.id, "role": "viewer" });
    for path in ["add-member", "remove-member"] {
        app.post(format!("/api/v1/admin/shared-drives/{path}"))
            .acting_as(&t.admin)
            .json(body.clone())
            .await
            .assert_ok();
    }
    assert_eq!(log_of("drive_member_added", t.mine.root_folder_id).await?.len(), 1);
    assert_eq!(log_of("drive_member_removed", t.mine.root_folder_id).await?.len(), 1);
    Ok(())
}

/// A moved folder inherits the members of its new parent, so moving a drive root would add them to
/// the drive without an admin.
#[laravel::test]
async fn moving_a_drive_root_cannot_bring_people_into_the_team(app: Application) -> laravel::Result<()> {
    let t = team().await?;
    join(&t.other, &t.manager, "editor").await?;
    let root = Folder::find_or_fail(t.mine.root_folder_id).await?;
    let body = json!({ "id": root.id, "name": root.name, "folder_id": t.other.root_folder_id });
    for user in [&t.manager, &t.admin] {
        app.post("/api/v1/folders/update")
            .acting_as(user)
            .json(body.clone())
            .await
            .assert_bad_request();
    }
    assert_eq!(Folder::find_or_fail(root.id).await?.folder_id, root.folder_id);
    assert_eq!(role_in(&t.mine, &t.outsider).await?, None);
    send(
        &app,
        &t.manager,
        "/accounts/lock",
        json!({ "user_id": t.outsider.id, "locked": true }),
    )
    .await
    .assert_not_found();

    // Renaming the root still works.
    let rename = json!({ "id": root.id, "name": "Renamed", "folder_id": root.folder_id });
    app.post("/api/v1/folders/update")
        .acting_as(&t.manager)
        .json(rename)
        .await
        .assert_ok();
    Ok(())
}
