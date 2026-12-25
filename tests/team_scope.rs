//! What a manager sees on the manager pages: only the shared drives they administer
//! (docs/ke-hoach-nhom-quan-ly.md, part 1). Admins keep seeing the whole system.

mod support;

use app::models::{File, FileRequest, Folder, ShareLink, User};
use app::modules::suspicious_login::LoginAttemptRow;
use app::services::activity_log::{ACTION_CREATED, ActivityLogService};
use app::services::shared_drives::{SharedDrive, SharedDriveService};
use laravel::db::{self, col, values};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

const IP: &str = "203.0.113.77";

/// A drive created by `admin` with `manager` as drive admin.
async fn managed_drive(admin: &User, manager: &User, name: &str) -> laravel::Result<SharedDrive> {
    let drive = support::shared_drive(admin, name).await?;
    join(&drive, manager, "admin").await?;
    Ok(drive)
}

async fn join(drive: &SharedDrive, user: &User, role: &str) -> laravel::Result<()> {
    SharedDriveService::add_member(drive.id, user.id, role)
        .await
        .map_err(|e| laravel::Error::msg(format!("add_member: {e:?}")))
}

async fn root_of(drive: &SharedDrive) -> laravel::Result<Folder> {
    Folder::find_or_fail(drive.root_folder_id).await
}

async fn file_in(folder: &Folder, owner: &User, size: i64) -> laravel::Result<File> {
    File::factory()
        .state(move |file, _| file.size(size))
        .for_(File::folder, folder)
        .for_(File::user, owner)
        .create()
        .await
}

async fn failed_login(user: &User) -> laravel::Result<String> {
    let id = uuid::Uuid::new_v4().to_string();
    LoginAttemptRow::create()
        .id(id.as_str())
        .user_type(std::any::type_name::<User>())
        .user_id(Some(user.id.to_string()))
        .identifier(Some(user.username.clone()))
        .successful(false)
        .blocked(false)
        .observed_at(Timestamp::from(laravel::now()).as_second())
        .data("{}".to_string())
        .ip_address(Some(IP.to_string()))
        .risk_score(Some(10))
        .await?;
    Ok(id)
}

async fn widgets(app: &Application, user: &User) -> Value {
    let json: Value = app
        .post("/api/v1/dashboard")
        .acting_as(user)
        .json(json!({}))
        .await
        .assert_ok()
        .json();
    let widgets = json["data"]["widgets"].clone();
    for (key, value) in widgets.as_object().expect("widgets") {
        assert!(value.get("error").is_none(), "widget {key} failed: {value}");
    }
    widgets
}

async fn listed(app: &Application, user: &User, path: &str, key: &str) -> Vec<Value> {
    let json: Value = app
        .get(format!("{path}?per_page=100"))
        .acting_as(user)
        .await
        .assert_ok()
        .json();
    json["data"][key]["data"].as_array().expect("page").clone()
}

async fn link_ids(app: &Application, user: &User) -> Vec<u64> {
    let mut ids: Vec<u64> = listed(app, user, "/api/v1/manager/share-links", "share_links")
        .await
        .iter()
        .map(|link| link["id"].as_u64().expect("id"))
        .collect();
    ids.sort_unstable();
    ids
}

#[laravel::test]
async fn dashboard_counts_only_the_managed_drives(app: Application) -> laravel::Result<()> {
    let home = support::root_folder().await?;
    let admin = User::factory().admin().create().await?;
    let manager = User::factory().manager().create().await?;
    let editor = User::factory().member().create().await?;
    let outsider = User::factory().member().create().await?;
    let mine = managed_drive(&admin, &manager, "Mine").await?;
    join(&mine, &editor, "editor").await?;
    let other = support::shared_drive(&admin, "Other").await?;
    join(&other, &outsider, "editor").await?;

    let root = root_of(&mine).await?;
    let sub = Folder::factory().child_of(&root).create().await?;
    let inside = file_in(&sub, &editor, 700).await?;
    let outside = file_in(&root_of(&other).await?, &outsider, 9_000).await?;
    let private = file_in(&home, &editor, 8_000).await?;
    // Trashed items inside the drive do not count.
    file_in(&sub, &editor, 50_000).await?.soft_delete().await?;
    Folder::factory().child_of(&root).trashed().create().await?;
    ShareLink::factory().of_file(&inside).create().await?;
    ShareLink::factory().of_file(&outside).create().await?;
    for folder in [&sub, &home] {
        FileRequest::factory()
            .for_(FileRequest::folder, folder)
            .create()
            .await?;
    }
    let seen = failed_login(&editor).await?;
    failed_login(&outsider).await?;
    failed_login(&admin).await?;
    for file in [&inside, &outside, &private] {
        ActivityLogService::record_file(&editor, ACTION_CREATED, file.id, None).await;
    }
    ActivityLogService::record_folder(&editor, ACTION_CREATED, sub.id, None).await;

    // The admin goes first: cached system-wide numbers must not reach the manager.
    let all = widgets(&app, &admin).await;
    let team = widgets(&app, &manager).await;
    let manager_view = app
        .post("/api/v1/dashboard")
        .acting_as(&manager)
        .json(json!({ "view": "manager" }))
        .await
        .assert_ok()
        .json()["data"]["widgets"]
        .clone();
    assert_eq!(manager_view["team_kpis"]["data"], team["team_kpis"]["data"]);
    assert_eq!(manager_view["failed_logins"]["data"], team["failed_logins"]["data"]);
    assert!(manager_view.get("storage").is_none());

    assert_eq!(
        team["team_kpis"]["data"],
        json!({ "members": 2, "folders": 2, "files": 1, "used_bytes": 700 })
    );
    assert!(all["team_kpis"]["data"]["files"].as_i64() >= Some(3));

    let top = &team["top_items"]["data"];
    assert_eq!(top["files"].as_array().map(Vec::len), Some(1));
    assert_eq!(top["files"][0]["id"], inside.id);
    assert_eq!(top["folders"].as_array().map(Vec::len), Some(1));
    assert_eq!(top["folders"][0]["id"], sub.id);

    let activity = &team["team"]["data"];
    assert_eq!(
        activity["share_links"],
        json!({ "active": 1, "revoked": 0, "expired": 0 })
    );
    let sum =
        |days: &Value, key: &str| -> i64 { days.as_array().unwrap().iter().filter_map(|d| d[key].as_i64()).sum() };
    // Uploads count what was uploaded, even if it is in the trash now.
    assert_eq!(sum(&activity["uploads_7d"], "count"), 2);
    assert_eq!(sum(&activity["logins_7d"], "failed"), 1);
    assert_eq!(activity["top_uploaders"].as_array().map(Vec::len), Some(1));
    assert_eq!(activity["top_uploaders"][0]["files"], 2);

    let logins = team["failed_logins"]["data"]["items"].as_array().expect("items");
    assert_eq!(logins.len(), 1);
    assert_eq!(logins[0]["id"], seen);
    assert!(logins[0].get("ip_address").is_none(), "{logins:?}");
    assert!(
        all["failed_logins"].to_string().contains(IP),
        "admins still see the address"
    );

    assert_eq!(team["file_requests"]["data"]["open"], 1);
    assert_eq!(team["file_requests"]["data"]["items"].as_array().map(Vec::len), Some(1));

    let log = &team["activity"]["data"];
    assert_eq!(log["scope"], "team");
    assert!(log["items"][0].get("properties").is_none(), "{log}");
    let mut subjects: Vec<String> = log["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|entry| format!("{}:{}", entry["subject_type"].as_str().unwrap(), entry["subject_id"]))
        .collect();
    subjects.sort();
    assert_eq!(subjects.len(), 2, "{log}");
    assert!(
        subjects[0].starts_with("file:") && subjects[1].starts_with("folder:"),
        "{log}"
    );
    assert_eq!(all["activity"]["data"]["scope"], "all");
    Ok(())
}

#[laravel::test]
async fn share_links_follow_the_folder_tree_of_the_managed_drives(app: Application) -> laravel::Result<()> {
    let home = support::root_folder().await?;
    let admin = User::factory().admin().create().await?;
    let manager = User::factory().manager().create().await?;
    let first = managed_drive(&admin, &manager, "First").await?;
    let second = managed_drive(&admin, &manager, "Second").await?;
    let root = root_of(&first).await?;
    let sub = Folder::factory().child_of(&root).create().await?;
    let elsewhere = Folder::factory().child_of(&home).create().await?;
    let file = file_in(&sub, &admin, 1).await?;

    let on_file = ShareLink::factory().of_file(&file).create().await?;
    let on_root = ShareLink::factory()
        .of_folder(&root_of(&second).await?)
        .create()
        .await?;
    let outside = ShareLink::factory().of_folder(&elsewhere).create().await?;
    // A file link whose file id equals a folder id of the drive must not match as a folder.
    let look_alike = ShareLink::factory()
        .state({
            let id = root.id;
            move |link, _| link.shareable_type("file").shareable_id(id)
        })
        .create()
        .await?;
    let expected = {
        let mut ids = vec![on_file.id, on_root.id];
        if root.id == file.id {
            ids.push(look_alike.id);
        }
        ids
    };
    assert_eq!(link_ids(&app, &manager).await, expected);
    assert!(link_ids(&app, &admin).await.contains(&outside.id));

    // Moving folders does not update roles, so the tree decides.
    let move_to = async |folder: &Folder, parent: &Folder| {
        db::table("folders")
            .filter(col("id").eq(folder.id))
            .update(values! { folder_id: parent.id })
            .await
    };
    move_to(&elsewhere, &root).await?;
    assert!(link_ids(&app, &manager).await.contains(&outside.id));
    move_to(&sub, &home).await?;
    assert!(!link_ids(&app, &manager).await.contains(&on_file.id));

    // A filter only narrows the scope.
    let json: Value = app
        .get(format!(
            "/api/v1/manager/share-links?filter[created_by]={}",
            outside.created_by
        ))
        .acting_as(&manager)
        .await
        .assert_ok()
        .json();
    assert_eq!(json["data"]["share_links"]["total"], 1);
    Ok(())
}

#[laravel::test]
async fn login_attempts_are_limited_to_members_and_hide_the_ip(app: Application) -> laravel::Result<()> {
    support::root_folder().await?;
    let admin = User::factory().admin().create().await?;
    let manager = User::factory().manager().create().await?;
    let viewer = User::factory().member().create().await?;
    let outsider = User::factory().member().create().await?;
    let drive = managed_drive(&admin, &manager, "Drive").await?;
    join(&drive, &viewer, "viewer").await?;
    let own = failed_login(&manager).await?;
    let seen = failed_login(&viewer).await?;
    let hidden = failed_login(&outsider).await?;
    // The drive's creator is one of its members, but an admin's sign-ins are not for managers.
    failed_login(&admin).await?;

    let rows = listed(&app, &manager, "/api/v1/manager/login-attempts", "attempts").await;
    let mut ids: Vec<&str> = rows.iter().map(|row| row["id"].as_str().unwrap()).collect();
    ids.sort_unstable();
    let mut expected = [own.as_str(), seen.as_str()];
    expected.sort_unstable();
    assert_eq!(ids, expected);
    assert!(rows.iter().all(|row| row.get("ip_address").is_none()), "{rows:?}");

    let rows = listed(&app, &admin, "/api/v1/manager/login-attempts", "attempts").await;
    let row = rows
        .iter()
        .find(|row| row["id"] == hidden)
        .expect("admins see everyone");
    assert_eq!(row["ip_address"], IP);
    Ok(())
}

#[laravel::test]
async fn managers_of_different_drives_do_not_share_numbers_or_filters(app: Application) -> laravel::Result<()> {
    support::root_folder().await?;
    let admin = User::factory().admin().create().await?;
    let one = User::factory().manager().create().await?;
    let two = User::factory().manager().create().await?;
    for (manager, name, size) in [(&one, "One", 100), (&two, "Two", 200)] {
        let drive = managed_drive(&admin, manager, name).await?;
        let file = file_in(&root_of(&drive).await?, &admin, size).await?;
        ShareLink::factory().of_file(&file).create().await?;
        ShareLink::factory().of_file(&file).revoked().create().await?;
    }
    for (manager, size) in [(&one, 100), (&two, 200), (&one, 100)] {
        assert_eq!(widgets(&app, manager).await["team_kpis"]["data"]["used_bytes"], size);
    }

    let json: Value = app
        .get("/api/v1/manager/share-links?filter[revoked]=true&include=creator")
        .acting_as(&one)
        .await
        .assert_ok()
        .json();
    assert_eq!(json["data"]["share_links"]["total"], 1);
    app.get(format!("/api/v1/manager/login-attempts?filter[user_id]={}", two.id))
        .acting_as(&one)
        .await
        .assert_status(400);
    Ok(())
}

#[laravel::test]
async fn a_manager_without_a_drive_sees_nothing_and_is_told_why(app: Application) -> laravel::Result<()> {
    let home = support::root_folder().await?;
    let admin = User::factory().admin().create().await?;
    let manager = User::factory().manager().create().await?;
    // Being an editor of a drive is not managing it.
    let drive = support::shared_drive(&admin, "Drive").await?;
    join(&drive, &manager, "editor").await?;
    let file = file_in(&root_of(&drive).await?, &admin, 5).await?;
    ShareLink::factory().of_file(&file).create().await?;
    FileRequest::factory().for_(FileRequest::folder, &home).create().await?;
    failed_login(&manager).await?;

    let team = widgets(&app, &manager).await;
    assert_eq!(
        team["team_kpis"]["data"],
        json!({ "members": 0, "folders": 0, "files": 0, "used_bytes": 0 })
    );
    assert_eq!(team["failed_logins"]["data"]["items"], json!([]));
    assert_eq!(team["file_requests"]["data"]["open"], 0);
    assert_eq!(team["activity"]["data"]["items"], json!([]));
    assert!(link_ids(&app, &manager).await.is_empty());
    assert!(
        listed(&app, &manager, "/api/v1/manager/login-attempts", "attempts")
            .await
            .is_empty()
    );

    for path in ["/manager/dashboard", "/manager/share-links", "/manager/login-attempts"] {
        for (user, no_team) in [(&manager, true), (&admin, false)] {
            app.get(path)
                .acting_as(user)
                .await
                .assert_ok()
                .assert_inertia()
                .equals("no_team", no_team);
        }
    }
    Ok(())
}

#[laravel::test]
async fn losing_the_drive_or_trashing_it_ends_access_at_once(app: Application) -> laravel::Result<()> {
    support::root_folder().await?;
    let admin = User::factory().admin().create().await?;
    let manager = User::factory().manager().create().await?;
    let kept = managed_drive(&admin, &manager, "Kept").await?;
    let lost = managed_drive(&admin, &manager, "Lost").await?;
    for drive in [&kept, &lost] {
        let file = file_in(&root_of(drive).await?, &admin, 10).await?;
        ShareLink::factory().of_file(&file).create().await?;
    }
    let files = async || widgets(&app, &manager).await["team_kpis"]["data"]["files"].clone();
    assert_eq!(files().await, 2);

    SharedDriveService::remove_member(lost.id, manager.id)
        .await
        .map_err(|e| laravel::Error::msg(format!("remove_member: {e:?}")))?;
    assert_eq!(files().await, 1, "cached numbers of the old scope must not be served");
    assert_eq!(link_ids(&app, &manager).await.len(), 1);

    root_of(&kept).await?.soft_delete().await?;
    assert_eq!(files().await, 0);
    assert!(link_ids(&app, &manager).await.is_empty());
    Ok(())
}
