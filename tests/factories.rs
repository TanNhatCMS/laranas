//! Test parity cho 3 factory mac dinh (UserFactory, FolderFactory,
//! FileFactory) va cac state moi (xem .bangiao/ke-hoach-seeder-sync.md §4.2).
//!
//! FileFactory tu tao folder + user cha khi khong co or_; test khong assert id cu the.
mod support;

use app::models::{
    DiskMigration, File, FileRequest, Folder, PlacementRule, ShareLink, StorageDisk, TYPES, UploadSession, User,
};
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
        folder_id: None::<u64>,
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
        folder_id: None::<u64>,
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

#[laravel::test]
async fn file_factory_creates_its_own_folder_and_user(app: Application) -> laravel::Result<()> {
    let file = File::factory().create().await?;
    app.assert_model_exists(&Folder::find_or_fail(file.folder_id).await?)
        .await;
    app.assert_model_exists(&User::find_or_fail(file.user_id).await?).await;
    Ok(())
}

#[laravel::test]
async fn file_factory_states(app: Application) -> laravel::Result<()> {
    let (user, root) = make_file_owner().await?;
    let disk = StorageDisk::factory().create().await?;
    let file = File::factory()
        .for_(File::folder, &root)
        .for_(File::user, &user)
        .image()
        .trashed()
        .on_disk(&disk)
        .create()
        .await?;
    assert_eq!(file.folder_id, root.id);
    assert_eq!(file.user_id, user.id);
    assert_eq!(file.file_type, "image");
    assert!(file.is_trashed());
    assert_eq!(file.disk_id, Some(disk.id));
    let _ = app;
    Ok(())
}

#[laravel::test]
async fn user_and_folder_states(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let manager = User::factory().manager().create().await?;
    let member = User::factory().member().create().await?;
    assert!(admin.has_role("admin").await?);
    assert!(manager.has_role("manager").await? && !manager.has_role("admin").await?);
    assert!(member.role_names().await?.is_empty());

    let root = Folder::factory().root().create().await?;
    let child = Folder::factory()
        .child_of(&root)
        .trashed()
        .authored(&admin)
        .create()
        .await?;
    assert_eq!(root.folder_id, None);
    assert_eq!(child.folder_id, Some(root.id));
    assert!(child.is_trashed());
    assert!(child.has_role(&admin, "admin").await?);
    let _ = app;
    Ok(())
}

#[laravel::test]
async fn disk_factories_and_states(_app: Application) -> laravel::Result<()> {
    let local = support::local_disk().await?;
    assert_eq!(local.driver, "local");
    assert!(local.is_enabled && !local.read_only && !local.is_default);
    let s3 = StorageDisk::factory().s3().offline().create().await?;
    assert_eq!((s3.driver.as_str(), s3.health_status.as_str()), ("s3", "offline"));
    assert!(!StorageDisk::factory().disabled().create().await?.is_enabled);
    assert!(StorageDisk::factory().read_only().create().await?.read_only);

    let default = StorageDisk::factory().default_disk().create().await?;
    assert_eq!(
        StorageDisk::query()
            .filter(StorageDisk::is_default.eq(true))
            .count()
            .await?,
        1
    );
    assert!(StorageDisk::find_or_fail(default.id).await?.is_default);

    let migration = DiskMigration::factory()
        .for_(DiskMigration::source, &local)
        .for_(DiskMigration::target, &s3)
        .running()
        .create()
        .await?;
    assert_eq!((migration.source_disk_id, migration.target_disk_id), (local.id, s3.id));
    assert_eq!(migration.status, "running");
    assert_eq!(DiskMigration::factory().cancelled().create().await?.status, "cancelled");
    assert!(
        DiskMigration::factory()
            .completed()
            .create()
            .await?
            .finished_at
            .is_some()
    );

    let folder = Folder::factory().create().await?;
    let rule = PlacementRule::factory()
        .for_(PlacementRule::disk, &local)
        .by_folder(&folder)
        .create()
        .await?;
    assert_eq!((rule.folder_id, rule.disk_id), (Some(folder.id), local.id));
    let owner = User::factory().admin().create().await?;
    let drive = support::shared_drive(&owner, "Team").await?;
    let rule = PlacementRule::factory().by_shared_drive(drive.id).create().await?;
    assert_eq!((rule.shared_drive_id, rule.folder_id), (Some(drive.id), None));
    Ok(())
}

#[laravel::test]
async fn share_upload_and_request_factories(_app: Application) -> laravel::Result<()> {
    let file = File::factory().create().await?;
    let link = ShareLink::factory()
        .of_file(&file)
        .with_token("abc")
        .expired()
        .create()
        .await?;
    assert_eq!((link.shareable_type.as_str(), link.shareable_id), ("file", file.id));
    assert_eq!(link.token_hash, app::services::share_links::hash_token("abc"));
    assert!(link.expires_at.is_some());
    assert!(
        ShareLink::factory()
            .revoked()
            .block_download()
            .create()
            .await?
            .revoked_at
            .is_some()
    );

    let session = UploadSession::factory().expired().create().await?;
    assert_eq!(session.status, "expired");
    let request = FileRequest::factory().expired().create().await?;
    assert!(request.expires_at.is_some());
    Ok(())
}

#[laravel::test]
async fn support_helpers_for_non_model_entities(app: Application) -> laravel::Result<()> {
    let owner = support::user_with_role("admin").await?;
    let folder = support::root_folder().await?;
    let disk = support::local_disk().await?;
    let file = File::factory()
        .for_(File::folder, &folder)
        .for_(File::user, &owner)
        .on_disk(&disk)
        .with_path("content.txt")
        .create()
        .await?;
    support::put_content(&file, b"one").await?;
    let version = support::file_version(&file, b"two").await?;
    assert_eq!(version.file_id, file.id);
    support::star(&owner, &file).await?;
    support::star(&owner, &file).await?;
    app.assert_database_has("file_stars", json!({ "user_id": owner.id, "starrable_id": file.id }))
        .await;
    let comment = support::comment(&owner, &file, "hello").await?;
    assert_eq!(comment.file_id, file.id);
    Ok(())
}
