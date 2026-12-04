use app::models::{File, Folder, User};
use app::services::permissions;
use laravel::model::create;
use laravel::testing::prelude::*;

async fn make_admin() -> laravel::Result<User> {
    let user = create!(User {
        name: "Admin",
        username: "admin",
        password: "password",
    })
    .await?;
    permissions::assign_role(user.id, "admin").await?;
    Ok(user)
}

async fn make_user(username: &str, name: &str) -> laravel::Result<User> {
    create!(User {
        name: name,
        username: username,
        password: "password",
    })
    .await
}

async fn make_root() -> laravel::Result<Folder> {
    create!(Folder {
        name: "Home",
        folder_id: None::<u64>,
    })
    .await
}

async fn make_file(folder_id: u64, user_id: u64, name: &str) -> laravel::Result<File> {
    create!(File {
        name: Some(name.to_string()),
        path: Some(format!("files/{name}")),
        file_type: "image".to_string(),
        size: "70".to_string(),
        folder_id: folder_id,
        user_id: user_id,
    })
    .await
}

async fn create_folder_via_api(app: &Application, admin: &User, parent_id: u64, name: &str) -> u64 {
    let res = app
        .post("/api/v1/folders/create")
        .acting_as(admin)
        .json(json!({ "name": name, "id": parent_id }))
        .await;
    res.assert_ok();
    res.json()["data"]["folder"]["id"]
        .as_u64()
        .expect("folder id trong response")
}

async fn add_user_to_folder(app: &Application, admin: &User, user_id: u64, folder_id: u64, role: &str) {
    app.post("/api/v1/admin/folder/add-user")
        .acting_as(admin)
        .json(json!({ "authorization": [{ "user_id": user_id, "role": role, "folder_id": folder_id }] }))
        .await
        .assert_ok();
}

#[laravel::test]
async fn admin_search_finds_files_and_folders_by_name(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let folder_id = create_folder_via_api(&app, &admin, root.id, "Bao cao nam").await;
    let _file = make_file(root.id, admin.id, "bao-cao-tong-ket.png").await?;
    let res = app
        .post("/api/v1/file/search")
        .acting_as(&admin)
        .json(json!({ "name": "Bao" }))
        .await;
    res.assert_ok();
    assert!(
        res.json()["data"]["files"]
            .as_array()
            .is_some_and(|f| f.iter().any(|x| x["name"].as_str() == Some("bao-cao-tong-ket.png"))),
        "search admin phai tim thay file theo ten"
    );
    assert!(
        res.json()["data"]["folders"]
            .as_array()
            .is_some_and(|f| f.iter().any(|x| x["id"].as_u64() == Some(folder_id))),
        "search admin phai tim thay folder theo ten"
    );
    Ok(())
}

#[laravel::test]
async fn non_admin_accent_insensitive_folder_search(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    // Ten co dau; tim khong dau phai ra (services/accents.rs).
    let folder_id = create_folder_via_api(&app, &admin, root.id, "Báo cáo tài chính").await;
    let viewer = make_user("timkiem", "Nguoi Tim Kiem").await?;
    add_user_to_folder(&app, &admin, viewer.id, folder_id, "viewer").await;

    let res = app
        .post("/api/v1/file/search")
        .acting_as(&viewer)
        .json(json!({ "name": "bao cao" }))
        .await;
    res.assert_ok();
    assert!(
        res.json()["data"]["folders"]
            .as_array()
            .is_some_and(|f| f.iter().any(|x| x["id"].as_u64() == Some(folder_id))),
        "search khong dau 'bao cao' phai tim thay folder 'Báo cáo tài chính'"
    );
    Ok(())
}

#[laravel::test]
async fn search_is_trashed_only_finds_trashed(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let file = make_file(root.id, admin.id, "cu-ky.png").await?;

    // Chua xoa: search thuong thay, search trash khong thay.
    let normal = app
        .post("/api/v1/file/search")
        .acting_as(&admin)
        .json(json!({ "name": "cu-ky" }))
        .await;
    assert!(
        normal.json()["data"]["files"].as_array().map(|a| a.len()) == Some(1),
        "file chua xoa phai co trong search thuong"
    );
    let trashed_before = app
        .post("/api/v1/file/search")
        .acting_as(&admin)
        .json(json!({ "name": "cu-ky", "is_trashed": true }))
        .await;
    assert_eq!(
        trashed_before.json()["data"]["files"].as_array().map(|a| a.len()),
        Some(0)
    );

    // Xoa mem: nguoc lai.
    app.post("/api/v1/file/delete")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await
        .assert_ok();
    let normal_after = app
        .post("/api/v1/file/search")
        .acting_as(&admin)
        .json(json!({ "name": "cu-ky" }))
        .await;
    assert_eq!(
        normal_after.json()["data"]["files"].as_array().map(|a| a.len()),
        Some(0)
    );
    let trashed_after = app
        .post("/api/v1/file/search")
        .acting_as(&admin)
        .json(json!({ "name": "cu-ky", "is_trashed": true }))
        .await;
    assert_eq!(
        trashed_after.json()["data"]["files"].as_array().map(|a| a.len()),
        Some(1),
        "file da xoa mem phai co trong search is_trashed"
    );
    Ok(())
}

#[laravel::test]
async fn my_folders_non_admin_only_returns_role_folders(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let mine_id = create_folder_via_api(&app, &admin, root.id, "Cua toi").await;
    let _other_id = create_folder_via_api(&app, &admin, root.id, "Cua nguoi khac").await;
    let viewer = make_user("chicua", "Nguoi Chi Cua").await?;
    add_user_to_folder(&app, &admin, viewer.id, mine_id, "viewer").await;

    let res = app
        .post("/api/v1/auth/my-folder")
        .acting_as(&viewer)
        .json(json!({}))
        .await;
    res.assert_ok();
    let folders = res.json()["data"]["folders"]["data"].clone();
    let ids: Vec<u64> = folders
        .as_array()
        .map(|a| a.iter().filter_map(|f| f["id"].as_u64()).collect())
        .unwrap_or_default();
    assert!(ids.contains(&mine_id), "my-folder phai co folder theo role");
    assert!(
        !ids.contains(&_other_id),
        "my-folder khong duoc lo folder ngoai role (tim thay: {ids:?})"
    );
    assert!(
        folders
            .as_array()
            .is_some_and(|a| a.iter().any(|f| f["role"].as_str() == Some("viewer"))),
        "my-folder phai gan role 'viewer'"
    );

    // Admin thay tat ca + role 'Super admin'.
    let admin_res = app
        .post("/api/v1/auth/my-folder")
        .acting_as(&admin)
        .json(json!({}))
        .await;
    admin_res.assert_ok();
    assert!(
        admin_res.json()["data"]["folders"]["data"]
            .as_array()
            .is_some_and(|a| a.iter().any(|f| f["role"].as_str() == Some("Super admin"))),
        "admin my-folder phai co role 'Super admin'"
    );
    Ok(())
}

#[laravel::test]
async fn trash_non_admin_only_sees_own_folders(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let mine_id = create_folder_via_api(&app, &admin, root.id, "Cho phep").await;
    let other_id = create_folder_via_api(&app, &admin, root.id, "Khong cho phep").await;
    let viewer = make_user("rac", "Nguoi Xem Rac").await?;
    add_user_to_folder(&app, &admin, viewer.id, mine_id, "viewer").await;

    let mine_file = make_file(mine_id, admin.id, "trong-phep.png").await?;
    let other_file = make_file(other_id, admin.id, "ngoai-phep.png").await?;
    for file_id in [mine_file.id, other_file.id] {
        app.post("/api/v1/file/delete")
            .acting_as(&admin)
            .json(json!({ "id": file_id }))
            .await
            .assert_ok();
    }

    let res = app.post("/api/v1/trash").acting_as(&viewer).json(json!({})).await;
    res.assert_ok();
    let files = res.json()["data"]["trash"]["files"].clone();
    assert!(
        files
            .as_array()
            .is_some_and(|f| f.iter().any(|x| x["id"].as_u64() == Some(mine_file.id))),
        "trash cua viewer phai co file trong folder theo role"
    );
    assert!(
        files
            .as_array()
            .is_some_and(|f| f.iter().all(|x| x["id"].as_u64() != Some(other_file.id))),
        "trash cua viewer khong duoc lo file ngoai role"
    );
    Ok(())
}

#[laravel::test]
async fn folder_create_assigns_admin_role_and_permissions(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let folder_id = create_folder_via_api(&app, &admin, root.id, "Moi tao").await;
    // Nguoi tao co role Folder.{id}.admin -> co quyen update/delete.
    assert!(
        admin.has_role(&format!("Folder.{folder_id}.admin")).await?,
        "nguoi tao folder phai duoc gan role Folder.{folder_id}.admin"
    );
    assert!(
        admin.has_permission_to(&format!("Folder.{folder_id}.delete")).await?,
        "role admin cua folder phai co permission delete"
    );
    Ok(())
}
