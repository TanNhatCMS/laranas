//! Test parity cho 3 factory mac dinh (`UserFactory`, `FolderFactory`,
//! `FileFactory`) sau vong dong bo voi repo nguon (xem
//! `.bangiao/ke-hoach-seeder-sync.md` §4.2).
//!
//! Luu y: `FileFactory` mac dinh `folder_id = 1, user_id = 1` (le co chu y,
//! ke-hoach §1 dong 11), nhung sequence cua DB test khong reset sau moi
//! test nen id 1 khong chac ton tai. Test file vi vay override 2 cot FK
//! sang folder/user that vua tao (`create!(File::factory() { ... })`) va
//! chi assert 4 field mac dinh con lai (name/path/type/size); gia tri
//! mac dinh 1/1 khong doi va da ghi trong ke-hoach.

use app::models::{File, Folder, TYPES, User};
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn user_factory_password_is_1234(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    // Login bang mat khau mac dinh moi cua factory -> 200.
    app.post("/api/v1/auth/login")
        .json(json!({ "username": user.username, "password": "1234" }))
        .await
        .assert_ok()
        .assert_json(json!({ "success": true, "data": { "user": { "username": user.username } } }));

    // Mat khau mac dinh cu ("password") khong con dung duoc -> 401.
    app.post("/api/v1/auth/login")
        .json(json!({ "username": user.username, "password": "password" }))
        .await
        .assert_unauthorized();

    Ok(())
}

#[laravel::test]
async fn user_factory_has_remember_token_of_length_10(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = user
        .remember_token
        .as_ref()
        .expect("user factory phai co remember_token");
    assert_eq!(token.as_str().len(), 10, "remember_token phai dai dung 10 ky tu");

    // Doi chieu: user tao bang `create!` tran khong co remember_token.
    let plain = create!(User {
        name: "Plain User",
        username: "plain-user",
        password: "password",
    })
    .await?;
    assert!(
        plain.remember_token.is_none(),
        "user tao bang create! tran phai co remember_token = None"
    );

    let _ = app;
    Ok(())
}

#[laravel::test]
async fn user_factory_name_and_username(app: Application) -> laravel::Result<()> {
    let first = User::factory().create().await?;
    assert!(!first.name.is_empty(), "name factory khong duoc rong");
    assert!(
        first.name.contains(' '),
        "name factory phai la ten nguoi (chua khoang trang), nhan duoc {:?}",
        first.name
    );

    let second = User::factory().create().await?;
    assert_ne!(
        first.username, second.username,
        "2 user factory lien tiep phai co username khac nhau"
    );

    let _ = app;
    Ok(())
}

#[laravel::test]
async fn folder_factory_name_is_person_name(app: Application) -> laravel::Result<()> {
    let folder = Folder::factory().create().await?;
    assert!(!folder.name.is_empty(), "name factory khong duoc rong");
    assert!(
        folder.name.contains(' '),
        "name factory phai la ten nguoi (chua khoang trang), nhan duoc {:?}",
        folder.name
    );
    assert!(
        folder.folder_id.is_none(),
        "folder factory mac dinh phai co folder_id = None"
    );

    let _ = app;
    Ok(())
}

#[laravel::test]
async fn folder_factory_names_are_unique_under_same_parent(app: Application) -> laravel::Result<()> {
    let parent = create!(Folder {
        name: "Parent Folder",
        folder_id: None::<i64>,
    })
    .await?;

    let mut names = Vec::new();
    for _ in 0..3 {
        let child = create!(Folder::factory() {
            folder_id: Some(parent.id),
        })
        .await?;
        assert_eq!(child.folder_id, Some(parent.id));
        names.push(child.name);
    }
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 3, "3 folder cung cha phai co ten khac nhau (unique)");

    let _ = app;
    Ok(())
}

async fn make_file_owner() -> laravel::Result<(User, Folder)> {
    let user = create!(User {
        name: "File Owner",
        username: "file-owner",
        password: "password",
    })
    .await?;
    let root = create!(Folder {
        name: "File Root",
        folder_id: None::<i64>,
    })
    .await?;
    Ok((user, root))
}

#[laravel::test]
async fn file_factory_defaults_match_source(app: Application) -> laravel::Result<()> {
    let (user, root) = make_file_owner().await?;
    let file = create!(File::factory() {
        folder_id: root.id,
        user_id: user.id,
    })
    .await?;

    let name = file.name.clone().expect("file factory phai co name");
    assert!(!name.is_empty(), "name factory khong duoc rong");

    let path = file.path.clone().expect("file factory phai co path");
    assert!(
        path.starts_with("http"),
        "path factory phai la URL gia (fake.url()), nhan duoc {path:?}"
    );

    assert!(
        TYPES.contains(&file.file_type.as_str()),
        "file_type phai thuoc TYPES, nhan duoc {:?}",
        file.file_type
    );

    let size: i64 = file.size.parse().expect("size factory phai parse duoc thanh so");
    assert!(
        (0..100000).contains(&size),
        "size factory phai nam trong 0..100000, nhan duoc {size}"
    );

    assert_eq!(file.folder_id, root.id);
    assert_eq!(file.user_id, user.id);

    let _ = app;
    Ok(())
}

#[laravel::test]
async fn file_factory_names_are_unique_and_type_varies(app: Application) -> laravel::Result<()> {
    let (user, root) = make_file_owner().await?;

    let mut names = Vec::new();
    for _ in 0..3 {
        let file = create!(File::factory() {
            folder_id: root.id,
            user_id: user.id,
        })
        .await?;
        names.push(file.name.expect("file factory phai co name"));
    }
    names.sort();
    names.dedup();
    assert_eq!(
        names.len(),
        3,
        "3 file factory lien tiep phai co ten khac nhau (unique)"
    );

    let mut types = Vec::new();
    for _ in 0..20 {
        let file = create!(File::factory() {
            folder_id: root.id,
            user_id: user.id,
        })
        .await?;
        types.push(file.file_type);
    }
    assert!(
        types.iter().any(|t| t != "document"),
        "20 file factory khong duoc toan la \"document\" (type phai random)"
    );

    let _ = app;
    Ok(())
}
