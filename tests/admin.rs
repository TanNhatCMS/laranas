use app::models::{Folder, User};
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
async fn register_validation_duplicate_username_returns_400(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let body = json!({
        "name": "Nguoi Trung",
        "username": "trung",
        "password": "password",
        "password_confirmation": "password",
    });
    app.post("/api/v1/auth/register")
        .acting_as(&admin)
        .json(body.clone())
        .await
        .assert_created();
    app.post("/api/v1/auth/register")
        .acting_as(&admin)
        .json(body)
        .await
        .assert_bad_request()
        .assert_json(json!({ "success": false }));
    // Ten khong hop le (chua so) -> 400.
    app.post("/api/v1/auth/register")
        .acting_as(&admin)
        .json(json!({
            "name": "Ten123",
            "username": "tenmoi",
            "password": "password",
            "password_confirmation": "password",
        }))
        .await
        .assert_bad_request();
    Ok(())
}

#[laravel::test]
async fn refresh_route_exists_and_requires_bearer(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    // Route refresh ton tai tu vong JWT (thay cho test cu
    // `refresh_route_does_not_exist` assert 404): khong co Bearer -> 401
    // chu khong phai 404. Bo test JWT day du nam o `tests/jwt.rs`
    // (Tester viet theo ke-hoach-jwt §7).
    app.post("/api/v1/auth/refresh")
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn admin_can_list_users_paginated_and_all(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    for i in 0..12 {
        make_user(&format!("user{i:02}"), &format!("Nguoi Dung {i}")).await?;
    }
    let page = app
        .post("/api/v1/admin/list-user")
        .acting_as(&admin)
        .json(json!({}))
        .await;
    page.assert_ok();
    assert_eq!(page.json()["data"]["users"]["total"].as_u64(), Some(13));
    assert_eq!(
        page.json()["data"]["users"]["data"].as_array().map(|a| a.len()),
        Some(10),
        "mac dinh paginate 10/trang"
    );
    let all = app
        .post("/api/v1/admin/list-user")
        .acting_as(&admin)
        .json(json!({ "get_all": true }))
        .await;
    all.assert_ok();
    assert_eq!(all.json()["data"]["users"].as_array().map(|a| a.len()), Some(13));
    Ok(())
}

#[laravel::test]
async fn non_admin_cannot_access_admin_routes(app: Application) -> laravel::Result<()> {
    let user = make_user("thuong", "Nguoi Thuong").await?;
    app.post("/api/v1/admin/list-user")
        .acting_as(&user)
        .json(json!({}))
        .await
        .assert_forbidden();
    app.post("/api/v1/admin/folder/home")
        .acting_as(&user)
        .json(json!({}))
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn edit_user_duplicate_username_returns_400(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let user_a = make_user("nguoia", "Nguoi A").await?;
    let user_b = make_user("nguoib", "Nguoi B").await?;
    app.post("/api/v1/admin/edit-user")
        .acting_as(&admin)
        .json(json!({ "id": user_b.id, "name": "Nguoi B", "username": "nguoia" }))
        .await
        .assert_bad_request();
    app.post("/api/v1/admin/edit-user")
        .acting_as(&admin)
        .json(json!({ "id": user_a.id, "name": "Nguoi A Moi", "username": "nguoia" }))
        .await
        .assert_ok()
        .assert_json(json!({ "success": true, "data": { "user": { "name": "Nguoi A Moi" } } }));
    Ok(())
}

#[laravel::test]
async fn delete_admin_returns_400_and_delete_regular_user_ok(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let user = make_user("xoa-duoc", "Nguoi Xoa Duoc").await?;
    app.post("/api/v1/admin/delete-user")
        .acting_as(&admin)
        .json(json!({ "id": admin.id }))
        .await
        .assert_bad_request();
    app.post("/api/v1/admin/delete-user")
        .acting_as(&admin)
        .json(json!({ "id": user.id }))
        .await
        .assert_ok();
    assert!(
        User::find(user.id).await?.is_none(),
        "user thuong phai bi xoa that khoi DB"
    );
    Ok(())
}

#[laravel::test]
async fn viewer_can_read_but_not_update_and_editor_cannot_delete(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let folder_id = create_folder_via_api(&app, &admin, root.id, "Chia se").await;
    let viewer = make_user("xem", "Nguoi Xem").await?;
    let editor = make_user("sua", "Nguoi Sua").await?;

    add_user_to_folder(&app, &admin, viewer.id, folder_id, "viewer").await;
    add_user_to_folder(&app, &admin, editor.id, folder_id, "editor").await;

    // Viewer doc duoc, doi ten thi 403.
    app.post("/api/v1/folders")
        .acting_as(&viewer)
        .json(json!({ "id": folder_id }))
        .await
        .assert_ok();
    app.post("/api/v1/folders/update")
        .acting_as(&viewer)
        .json(json!({ "id": folder_id, "name": "Doi ten" }))
        .await
        .assert_forbidden();
    // Editor doi ten duoc, xoa thi 403.
    app.post("/api/v1/folders/update")
        .acting_as(&editor)
        .json(json!({ "id": folder_id, "name": "Da sua ten" }))
        .await
        .assert_ok();
    app.post("/api/v1/folders/delete")
        .acting_as(&editor)
        .json(json!({ "id": folder_id }))
        .await
        .assert_forbidden();
    // Go viewer khoi folder -> het quyen doc.
    app.post("/api/v1/admin/folder/remove-user")
        .acting_as(&admin)
        .json(json!({ "authorization": [{ "user_id": viewer.id, "role": "viewer", "folder_id": folder_id }] }))
        .await
        .assert_ok();
    app.post("/api/v1/folders")
        .acting_as(&viewer)
        .json(json!({ "id": folder_id }))
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn folder_role_is_assigned_recursively_to_children(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let parent_id = create_folder_via_api(&app, &admin, root.id, "Cha").await;
    let child_id = create_folder_via_api(&app, &admin, parent_id, "Con").await;
    let viewer = make_user("xemcon", "Nguoi Xem Con").await?;
    add_user_to_folder(&app, &admin, viewer.id, parent_id, "viewer").await;
    // Role de quy xuong con: viewer doc duoc ca folder con.
    app.post("/api/v1/folders")
        .acting_as(&viewer)
        .json(json!({ "id": child_id }))
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn list_user_in_folder_returns_members(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let folder_id = create_folder_via_api(&app, &admin, root.id, "Nhom").await;
    let viewer = make_user("thanhvien", "Thanh Vien").await?;
    add_user_to_folder(&app, &admin, viewer.id, folder_id, "viewer").await;

    let res = app
        .post("/api/v1/admin/folder/list-user")
        .acting_as(&admin)
        .json(json!({ "folder_id": folder_id }))
        .await;
    res.assert_ok();
    assert!(
        res.json()["data"]["viewers"]
            .as_array()
            .is_some_and(|v| v.iter().any(|u| u["id"].as_u64() == Some(viewer.id))),
        "members.viewers phai co user vua them"
    );
    // Folder khong ton tai -> success:false (200 nhu goc).
    let missing = app
        .post("/api/v1/admin/folder/list-user")
        .acting_as(&admin)
        .json(json!({ "folder_id": 999_999 }))
        .await;
    missing.assert_ok();
    assert_eq!(missing.json()["success"].as_bool(), Some(false));
    Ok(())
}

#[laravel::test]
async fn folders_home_returns_tree_with_childrens(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    // folders_home hardcode parent_id=1 (nhu goc). Sequence trong DB test
    // khong reset giua cac test nen insert truc tiep id=1 nhu seed_admin.
    let now: laravel::time::Timestamp = laravel::now().into();
    laravel::db::table("folders")
        .insert(laravel::db::values! {
            id: 1,
            name: "Home",
            permission: "create,read,update,delete",
            created_at: now,
            updated_at: now,
        })
        .await?;
    laravel::db::query!("SELECT setval(pg_get_serial_sequence('folders', 'id'), (SELECT MAX(id) FROM folders))")
        .scalar::<i64>()
        .await?;
    let root = Folder::find(1).await?.expect("folder goc id=1");
    let child_id = create_folder_via_api(&app, &admin, root.id, "Cap mot").await;
    let _grandchild_id = create_folder_via_api(&app, &admin, child_id, "Cap hai").await;
    let res = app
        .post("/api/v1/admin/folder/home")
        .acting_as(&admin)
        .json(json!({}))
        .await;
    res.assert_ok();
    let data = res.json()["data"].clone();
    assert!(
        data.as_array()
            .is_some_and(|nodes| nodes.iter().any(|n| n["id"].as_u64() == Some(child_id)
                && n["childrens"].as_array().map(|c| !c.is_empty()).unwrap_or(false))),
        "folders_home phai tra cay co field `childrens` (giu ten goc)"
    );
    Ok(())
}

#[laravel::test]
async fn list_folders_of_user_for_non_admin_and_admin(app: Application) -> laravel::Result<()> {
    let admin = make_admin().await?;
    let root = make_root().await?;
    let folder_id = create_folder_via_api(&app, &admin, root.id, "Rieng").await;
    let viewer = make_user("rieng", "Nguoi Rieng").await?;
    add_user_to_folder(&app, &admin, viewer.id, folder_id, "viewer").await;

    let res = app
        .post("/api/v1/admin/list-folder-of-user")
        .acting_as(&admin)
        .json(json!({ "user_id": viewer.id }))
        .await;
    res.assert_ok();
    let folders = res.json()["data"]["folders"].clone();
    assert!(
        folders
            .as_array()
            .is_some_and(|f| f.iter().any(|x| x["id"].as_u64() == Some(folder_id)
                && x["role"].as_str() == Some("viewer")
                && x["model_role_created_at"].is_string())),
        "list-folders-of-user phai co folder + role + model_role_created_at"
    );

    // Target la admin -> chi message, khong co data.
    let admin_res = app
        .post("/api/v1/admin/list-folder-of-user")
        .acting_as(&admin)
        .json(json!({ "user_id": admin.id }))
        .await;
    admin_res.assert_ok();
    assert_eq!(
        admin_res.json()["message"].as_str(),
        Some("Admin có quyền tất cả thư mục.")
    );
    Ok(())
}
