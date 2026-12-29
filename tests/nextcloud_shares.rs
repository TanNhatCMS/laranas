//! Chia sẻ qua OCS (docs/spec-nextcloud-compat.md NC-16): thành viên folder, link, sharees.
mod support;

use app::models::{File, Folder, User};
use app::services::nextcloud::app_tokens::AppTokenService;
use base64::Engine as _;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const API: &str = "/ocs/v2.php/apps/files_sharing/api/v1";

async fn auth_of(user: &User) -> laravel::Result<String> {
    let password = AppTokenService::issue(user, "test").await?.password;
    let credentials = format!("{}:{password}", user.username);
    Ok(format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(credentials)
    ))
}

async fn folder_named(parent: &Folder, name: &'static str, author: &User) -> laravel::Result<Folder> {
    Folder::factory()
        .child_of(parent)
        .state(move |folder, _| folder.name(name))
        .authored(author)
        .create()
        .await
}

async fn list(app: &Application, auth: &str, query: &str) -> Vec<Value> {
    let res = app
        .get(format!("{API}/shares?format=json&{query}"))
        .header("authorization", auth)
        .await;
    res.assert_ok();
    res.json()["ocs"]["data"].as_array().expect("mảng share").clone()
}

#[laravel::test]
async fn member_shares_can_be_created_listed_changed_and_removed(app: Application) -> laravel::Result<()> {
    let home = support::root_folder().await?;
    let owner = User::factory().create().await?;
    let friend = User::factory().create().await?;
    let folder = folder_named(&home, "Plans", &owner).await?;
    let auth = auth_of(&owner).await?;

    // Client Android: form, không có format → XML.
    let res = app
        .post(format!("{API}/shares"))
        .header("authorization", &auth)
        .form([
            ("path", "/Plans/"),
            ("shareType", "0"),
            ("shareWith", friend.username.as_str()),
            ("permissions", "15"),
        ])
        .await;
    res.assert_ok()
        .assert_header("content-type", "application/xml; charset=utf-8");
    assert!(res.text().contains("<statuscode>200</statuscode>"), "{}", res.text());
    assert!(res.text().contains("<data><id>"), "id phải đứng đầu: {}", res.text());
    assert!(
        !res.text().contains("<url>"),
        "share người dùng không có url: {}",
        res.text()
    );
    assert!(folder.has_role(&friend, "editor").await?);

    let shares = list(&app, &auth, "path=%2FPlans%2F&reshares=true&subfiles=false").await;
    assert_eq!(shares.len(), 1, "{shares:?}");
    assert_eq!(shares[0]["share_type"], 0);
    assert_eq!(shares[0]["share_with"], json!(friend.username));
    assert_eq!(shares[0]["permissions"], 7);
    assert_eq!(shares[0]["path"], "/Plans");
    let id = shares[0]["id"].as_u64().expect("id");
    assert!(id <= i32::MAX as u64);
    // Không có `path`: cùng share đó trong danh sách của người gọi.
    assert_eq!(list(&app, &auth, "").await.len(), 1);

    let theirs = list(&app, &auth_of(&friend).await?, "shared_with_me=true").await;
    assert_eq!(theirs.len(), 1, "{theirs:?}");
    assert_eq!(theirs[0]["uid_owner"], json!(owner.username));

    app.put(format!("{API}/shares/{id}"))
        .header("authorization", &auth)
        .json(json!({ "permissions": "1" }))
        .await
        .assert_ok();
    assert!(folder.has_role(&friend, "viewer").await?);
    assert!(!folder.has_role(&friend, "editor").await?);

    app.delete(format!("{API}/shares/{id}"))
        .header("authorization", &auth)
        .await
        .assert_ok();
    assert!(!folder.has_role(&friend, "viewer").await?);
    Ok(())
}

#[laravel::test]
async fn link_shares_expose_the_token_only_once(app: Application) -> laravel::Result<()> {
    let home = support::root_folder().await?;
    let owner = User::factory().create().await?;
    let folder = folder_named(&home, "Public", &owner).await?;
    let auth = auth_of(&owner).await?;

    let res = app
        .post(format!("{API}/shares?format=json"))
        .header("authorization", &auth)
        .form([("path", "/Public"), ("shareType", "3")])
        .await;
    res.assert_ok();
    let share = res.json()["ocs"]["data"].clone();
    let token = share["token"].as_str().expect("token");
    assert_eq!(share["url"], json!(format!("http://localhost/s/{token}")));
    let id = share["id"].as_u64().expect("id");

    let listed = list(&app, &auth, "path=%2FPublic").await;
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(listed[0]["url"], Value::Null);
    // XML: phần tử token rỗng phải có mặt (client gọi getToken().length()).
    let xml = app
        .get(format!("{API}/shares?path=%2FPublic"))
        .header("authorization", &auth)
        .await
        .text();
    assert!(xml.contains("<token></token>"), "{xml}");

    app.put(format!("{API}/shares/{id}"))
        .header("authorization", &auth)
        .json(json!({ "expireDate": "2099-01-02", "hideDownload": "true", "permissions": "15" }))
        .await
        .assert_ok();
    app.assert_database_has(
        "share_links",
        json!({ "shareable_id": folder.id, "role": "editor", "block_download": true }),
    )
    .await;
    assert_eq!(
        list(&app, &auth, "path=%2FPublic").await[0]["expiration"],
        "2099-01-02 00:00:00"
    );

    app.delete(format!("{API}/shares/{id}"))
        .header("authorization", &auth)
        .await
        .assert_ok();
    assert!(list(&app, &auth, "path=%2FPublic").await.is_empty());
    Ok(())
}

#[laravel::test]
async fn invalid_requests_are_refused(app: Application) -> laravel::Result<()> {
    let home = support::root_folder().await?;
    let owner = User::factory().create().await?;
    let friend = User::factory().create().await?;
    let folder = folder_named(&home, "Docs", &owner).await?;
    File::factory()
        .for_(File::folder, &folder)
        .for_(File::user, &owner)
        .state(|file, _| file.name(Some("a.txt".to_string())).file_type("document"))
        .create()
        .await?;
    let auth = auth_of(&owner).await?;

    for form in [
        vec![
            ("path", "/Docs/a.txt"),
            ("shareType", "0"),
            ("shareWith", friend.username.as_str()),
        ],
        vec![("path", "/Docs"), ("shareType", "3"), ("password", "secret")],
        vec![("path", "/Docs"), ("shareType", "3"), ("expireDate", "2000-01-01")],
    ] {
        app.post(format!("{API}/shares"))
            .header("authorization", &auth)
            .form(form)
            .await
            .assert_bad_request();
    }
    app.assert_database_empty("share_links").await;
    Ok(())
}

#[laravel::test]
async fn only_folder_admins_manage_members_and_not_other_admins(app: Application) -> laravel::Result<()> {
    let home = support::root_folder().await?;
    let owner = User::factory().create().await?;
    let editor = User::factory().create().await?;
    let co_admin = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let folder = folder_named(&home, "Team", &owner).await?;
    folder.assign_roles_to_user(&editor, "editor").await?;
    folder.assign_roles_to_user(&co_admin, "admin").await?;
    let auth = auth_of(&editor).await?;
    let owner_share = folder.id << 14 | owner.id;

    for form in [
        vec![
            ("path", "/Team"),
            ("shareType", "0"),
            ("shareWith", stranger.username.as_str()),
        ],
        vec![("path", "/Team"), ("shareType", "3")],
    ] {
        app.post(format!("{API}/shares"))
            .header("authorization", &auth)
            .form(form)
            .await
            .assert_forbidden();
    }
    assert!(list(&app, &auth, "path=%2FTeam").await.is_empty());
    for auth in [auth, auth_of(&co_admin).await?] {
        app.delete(format!("{API}/shares/{owner_share}"))
            .header("authorization", &auth)
            .await
            .assert_forbidden();
    }
    assert!(folder.has_role(&owner, "admin").await?);
    Ok(())
}

#[laravel::test]
async fn drive_members_are_managed_by_global_admins_only(app: Application) -> laravel::Result<()> {
    support::root_folder().await?;
    let admin = User::factory().admin().create().await?;
    let manager = User::factory().manager().create().await?;
    let victim = User::factory().create().await?;
    let drive = support::shared_drive(&admin, "Sales").await?;
    let root = Folder::find_alive(drive.root_folder_id).await?.expect("gốc drive");
    root.assign_roles_to_user(&manager, "admin").await?;

    app.post(format!("{API}/shares"))
        .header("authorization", auth_of(&manager).await?)
        .form([
            ("path", "/Sales"),
            ("shareType", "0"),
            ("shareWith", victim.username.as_str()),
        ])
        .await
        .assert_forbidden();
    assert!(!root.has_role(&victim, "viewer").await?);
    Ok(())
}

#[laravel::test]
async fn sharees_are_found_without_accents_and_exclude_the_caller(app: Application) -> laravel::Result<()> {
    let me = User::factory()
        .state(|user, _| user.name("Nguyễn Văn Tôi"))
        .create()
        .await?;
    let other = User::factory()
        .state(|user, _| user.name("Nguyễn Thị Đào"))
        .create()
        .await?;
    let auth = auth_of(&me).await?;

    let res = app
        .get(format!(
            "{API}/sharees?format=json&itemType=file&search=nguyen&page=1&perPage=50"
        ))
        .header("authorization", &auth)
        .await;
    res.assert_ok();
    let data = res.json()["ocs"]["data"].clone();
    assert_eq!(
        data["users"],
        json!([{ "label": other.name, "value": { "shareType": 0, "shareWith": other.username } }])
    );
    for group in ["users", "groups", "remotes", "remote_groups", "emails"] {
        assert!(data["exact"][group].is_array() && data[group].is_array(), "{data}");
    }
    let empty = app
        .get(format!("{API}/sharees?format=json&search="))
        .header("authorization", &auth)
        .await;
    assert_eq!(empty.json()["ocs"]["data"]["users"], json!([]));
    Ok(())
}
