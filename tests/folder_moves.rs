//! Moving a folder through `POST /api/v1/folders/update` (`folder_id` = new parent).
mod support;

use app::models::{File, Folder, User};
use app::services::quota::{QuotaAccount, QuotaService};
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

async fn move_folder(app: &Application, actor: &User, folder: &Folder, target: u64) -> TestResponse {
    app.post("/api/v1/folders/update")
        .acting_as(actor)
        .json(json!({ "id": folder.id, "name": folder.name, "folder_id": target }))
        .await
}

async fn parent_of(folder: &Folder) -> laravel::Result<Option<u64>> {
    Ok(Folder::find_with_trashed(folder.id).await?.expect("folder").folder_id)
}

#[laravel::test]
async fn a_move_needs_permission_on_the_destination(app: Application) -> laravel::Result<()> {
    let home = support::root_folder().await?;
    let (owner, stranger) = (User::factory().create().await?, User::factory().create().await?);
    let source = Folder::factory().child_of(&home).authored(&owner).create().await?;
    let moved = Folder::factory().child_of(&source).authored(&owner).create().await?;
    let foreign = Folder::factory().child_of(&home).authored(&stranger).create().await?;

    move_folder(&app, &owner, &moved, foreign.id).await.assert_forbidden();
    foreign.assign_roles_to_user(&owner, "viewer").await?;
    move_folder(&app, &owner, &moved, foreign.id).await.assert_forbidden();
    assert_eq!(parent_of(&moved).await?, Some(source.id));

    foreign.assign_roles_to_user(&owner, "editor").await?;
    move_folder(&app, &owner, &moved, foreign.id).await.assert_ok();
    assert_eq!(parent_of(&moved).await?, Some(foreign.id));
    Ok(())
}

#[laravel::test]
async fn a_global_admin_can_move_a_folder_anywhere(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let moved = Folder::factory().child_of(&home).create().await?;
    let target = Folder::factory().child_of(&home).create().await?;

    move_folder(&app, &admin, &moved, target.id).await.assert_ok();
    assert_eq!(parent_of(&moved).await?, Some(target.id));
    Ok(())
}

#[laravel::test]
async fn a_missing_or_trashed_destination_is_rejected(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let owner = User::factory().create().await?;
    let home = support::root_folder().await?;
    let moved = Folder::factory().child_of(&home).authored(&owner).create().await?;
    let trashed = Folder::factory()
        .child_of(&home)
        .trashed()
        .authored(&owner)
        .create()
        .await?;
    let gone = Folder::factory().child_of(&home).create().await?;
    gone.force_delete().await?;

    for actor in [&admin, &owner] {
        for target in [trashed.id, gone.id] {
            move_folder(&app, actor, &moved, target)
                .await
                .assert_not_found()
                .assert_json(json!({ "success": false }));
        }
    }
    assert_eq!(parent_of(&moved).await?, Some(home.id));
    Ok(())
}

#[laravel::test]
async fn a_folder_cannot_move_into_itself_or_its_descendants(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let moved = Folder::factory().child_of(&home).create().await?;
    let child = Folder::factory().child_of(&moved).create().await?;
    let grandchild = Folder::factory().child_of(&child).create().await?;

    for target in [moved.id, child.id, grandchild.id] {
        move_folder(&app, &admin, &moved, target)
            .await
            .assert_bad_request()
            .assert_json(json!({ "success": false }));
    }
    assert_eq!(parent_of(&moved).await?, Some(home.id));
    Ok(())
}

#[laravel::test]
async fn the_name_must_be_free_in_the_destination_only(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let source = Folder::factory().child_of(&home).create().await?;
    let target = Folder::factory().child_of(&home).create().await?;
    let moved = Folder::factory()
        .child_of(&source)
        .state(|folder, _| folder.name("Reports"))
        .create()
        .await?;
    Folder::factory()
        .child_of(&source)
        .state(|folder, _| folder.name("Taken here"))
        .create()
        .await?;
    let clash = Folder::factory()
        .child_of(&target)
        .state(|folder, _| folder.name("Reports"))
        .create()
        .await?;

    move_folder(&app, &admin, &moved, target.id)
        .await
        .assert_bad_request()
        .assert_json(json!({ "success": false }));
    assert_eq!(parent_of(&moved).await?, Some(source.id));

    // The database counts trashed folders too.
    clash.clone().soft_delete().await?;
    move_folder(&app, &admin, &moved, target.id).await.assert_bad_request();

    // A name used only next to the old place does not block a move with a rename.
    clash.force_delete().await?;
    app.post("/api/v1/folders/update")
        .acting_as(&admin)
        .json(json!({ "id": moved.id, "name": "Taken here", "folder_id": target.id }))
        .await
        .assert_ok();
    assert_eq!(parent_of(&moved).await?, Some(target.id));
    Ok(())
}

#[laravel::test]
async fn a_rejected_permission_list_changes_nothing(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let target = Folder::factory().child_of(&home).create().await?;
    let moved = Folder::factory()
        .child_of(&home)
        .state(|folder, _| folder.name("Before"))
        .create()
        .await?;

    app.post("/api/v1/folders/update")
        .acting_as(&admin)
        .json(json!({ "id": moved.id, "name": "After", "folder_id": target.id, "permission": "read,fly" }))
        .await
        .assert_bad_request();
    let unchanged = Folder::find_alive(moved.id).await?.expect("folder");
    assert_eq!(
        (unchanged.name.as_str(), unchanged.folder_id),
        ("Before", Some(home.id))
    );
    Ok(())
}

/// Stored usage equals the usage computed from the files, for the users and the drives.
async fn assert_usage_matches(users: &[&User], drives: &[u64]) -> laravel::Result<()> {
    for user in users {
        let stored = QuotaService::usage(user.id).await?.used_bytes;
        assert_eq!(stored, QuotaService::compute_used(user.id).await?, "user {}", user.id);
    }
    for drive in drives {
        let stored = QuotaService::drive_usage(*drive).await?.used_bytes;
        assert_eq!(stored, QuotaService::compute_drive_used(*drive).await?, "drive {drive}");
    }
    Ok(())
}

#[laravel::test]
async fn moving_in_and_out_of_a_drive_moves_the_quota_usage(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    // `late` has no quota row until the move.
    let (early, late) = (User::factory().create().await?, User::factory().create().await?);
    let moved = Folder::factory().child_of(&home).create().await?;
    let child = Folder::factory().child_of(&moved).create().await?;
    File::factory()
        .for_(File::folder, &moved)
        .for_(File::user, &early)
        .state(|file, _| file.size(100))
        .create()
        .await?;
    File::factory()
        .for_(File::folder, &child)
        .for_(File::user, &early)
        .state(|file, _| file.size(20))
        .trashed()
        .create()
        .await?;
    File::factory()
        .for_(File::folder, &child)
        .for_(File::user, &late)
        .state(|file, _| file.size(7))
        .create()
        .await?;
    File::factory()
        .for_(File::folder, &home)
        .for_(File::user, &early)
        .state(|file, _| file.size(3))
        .create()
        .await?;
    assert_eq!(QuotaService::usage(early.id).await?.used_bytes, 123);
    let first = support::shared_drive(&admin, "First").await?;
    let second = support::shared_drive(&admin, "Second").await?;

    move_folder(&app, &admin, &moved, first.root_folder_id)
        .await
        .assert_ok();
    assert_eq!(QuotaService::usage(early.id).await?.used_bytes, 3);
    assert_eq!(QuotaService::drive_usage(first.id).await?.used_bytes, 127);
    assert_usage_matches(&[&early, &late], &[first.id, second.id]).await?;

    move_folder(&app, &admin, &moved, second.root_folder_id)
        .await
        .assert_ok();
    assert_eq!(QuotaService::drive_usage(second.id).await?.used_bytes, 127);
    assert_usage_matches(&[&early, &late], &[first.id, second.id]).await?;

    move_folder(&app, &admin, &moved, home.id).await.assert_ok();
    assert_eq!(QuotaService::usage(early.id).await?.used_bytes, 123);
    assert_usage_matches(&[&early, &late], &[first.id, second.id]).await?;
    Ok(())
}

#[laravel::test]
async fn a_folder_that_does_not_fit_the_drive_stays_where_it_is(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let owner = User::factory().create().await?;
    let home = support::root_folder().await?;
    let moved = Folder::factory().child_of(&home).create().await?;
    let empty = Folder::factory().child_of(&home).create().await?;
    File::factory()
        .for_(File::folder, &moved)
        .for_(File::user, &owner)
        .state(|file, _| file.size(100))
        .create()
        .await?;
    let drive = support::shared_drive(&admin, "Small").await?;
    QuotaService::set_drive_quota(drive.id, 99).await?;

    move_folder(&app, &admin, &moved, drive.root_folder_id)
        .await
        .assert_status(413)
        .assert_json(json!({ "success": false, "data": { "used_bytes": 0, "quota_bytes": 99 } }));
    assert_eq!(parent_of(&moved).await?, Some(home.id));
    assert_eq!(QuotaService::usage(owner.id).await?.used_bytes, 100);
    assert_usage_matches(&[&owner], &[drive.id]).await?;

    move_folder(&app, &admin, &empty, drive.root_folder_id)
        .await
        .assert_ok();
    QuotaService::set_drive_quota(drive.id, 100).await?;
    move_folder(&app, &admin, &moved, drive.root_folder_id)
        .await
        .assert_ok();
    assert_eq!(QuotaService::drive_usage(drive.id).await?.used_bytes, 100);
    assert_usage_matches(&[&owner], &[drive.id]).await?;
    Ok(())
}

#[laravel::test]
async fn moving_a_file_moves_its_usage_and_respects_the_drive_quota(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let owner = User::factory().create().await?;
    let home = support::root_folder().await?;
    let file = File::factory()
        .for_(File::folder, &home)
        .for_(File::user, &owner)
        .state(|file, _| file.size(100))
        .create()
        .await?;
    let drive = support::shared_drive(&admin, "Small").await?;
    QuotaService::set_drive_quota(drive.id, 99).await?;
    let move_file = async |folder_id: u64| {
        app.post("/api/v1/file/update")
            .acting_as(&admin)
            .json(json!({ "id": file.id, "name": file.name, "folder_id": folder_id }))
            .await
    };

    move_file(drive.root_folder_id).await.assert_status(413);
    let kept = File::find_or_fail(file.id).await?;
    assert_eq!((kept.folder_id, kept.version), (home.id, file.version));
    assert_usage_matches(&[&owner], &[drive.id]).await?;

    QuotaService::set_drive_quota(drive.id, 100).await?;
    move_file(drive.root_folder_id).await.assert_ok();
    assert_eq!(File::find_or_fail(file.id).await?.folder_id, drive.root_folder_id);
    assert_eq!(QuotaService::usage(owner.id).await?.used_bytes, 0);
    assert_eq!(QuotaService::drive_usage(drive.id).await?.used_bytes, 100);

    move_file(home.id).await.assert_ok();
    assert_eq!(QuotaService::usage(owner.id).await?.used_bytes, 100);
    assert_usage_matches(&[&owner], &[drive.id]).await?;
    Ok(())
}

#[laravel::test]
async fn a_file_leaves_a_drive_only_when_its_uploader_has_room(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let owner = User::factory().create().await?;
    let home = support::root_folder().await?;
    let outside = Folder::factory().child_of(&home).create().await?;
    let drive = support::shared_drive(&admin, "Team").await?;
    let root = Folder::find_alive(drive.root_folder_id).await?.expect("drive root");
    let file = File::factory()
        .for_(File::folder, &root)
        .for_(File::user, &owner)
        .state(|file, _| file.size(60))
        .create()
        .await?;
    // Versions count too: 100 bytes leave the drive.
    db::query!(
        "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by) \
         VALUES ({file.id}, 1, 40, 'x', 'versions/x', {owner.id})"
    )
    .insert()
    .await?;
    let move_file = async |folder_id: u64| {
        app.post("/api/v1/file/update")
            .acting_as(&admin)
            .json(json!({ "id": file.id, "name": "renamed.txt", "folder_id": folder_id }))
            .await
    };

    // Factories write no usage; the drive got its quota row when it was created.
    QuotaService::adjust_account(QuotaAccount::Drive(drive.id), 100).await?;
    QuotaService::set_quota(owner.id, 99).await?;
    let refused = move_file(home.id).await;
    refused.assert_status(413);
    // The mover does not learn how much space the uploader has.
    assert!(refused.json().get("data").is_none());
    let kept = File::find_or_fail(file.id).await?;
    assert_eq!(
        (kept.folder_id, kept.name, kept.version),
        (drive.root_folder_id, file.name.clone(), file.version)
    );
    assert_eq!(QuotaService::usage(owner.id).await?.used_bytes, 0);
    assert_eq!(QuotaService::drive_usage(drive.id).await?.used_bytes, 100);

    QuotaService::set_quota(owner.id, 100).await?;
    move_file(home.id).await.assert_ok();
    assert_eq!(QuotaService::usage(owner.id).await?.used_bytes, 100);
    assert_usage_matches(&[&owner], &[drive.id]).await?;

    // Moving within the personal area charges nobody, even over the quota.
    QuotaService::set_quota(owner.id, 1).await?;
    move_file(outside.id).await.assert_ok();
    assert_eq!(File::find_or_fail(file.id).await?.folder_id, outside.id);
    Ok(())
}

#[laravel::test]
async fn a_folder_leaves_a_drive_only_when_every_uploader_has_room(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let (roomy, full) = (User::factory().create().await?, User::factory().create().await?);
    let home = support::root_folder().await?;
    let drive = support::shared_drive(&admin, "Team").await?;
    let root = Folder::find_alive(drive.root_folder_id).await?.expect("drive root");
    let moved = Folder::factory().child_of(&root).create().await?;
    let child = Folder::factory().child_of(&moved).create().await?;
    let empty = Folder::factory().child_of(&root).create().await?;
    // `full` has 30 bytes over two folders: a live file, a trashed one and its version.
    for (folder, owner, size) in [(&moved, &roomy, 50), (&moved, &full, 10)] {
        File::factory()
            .for_(File::folder, folder)
            .for_(File::user, owner)
            .state(move |file, _| file.size(size))
            .create()
            .await?;
    }
    let trashed = File::factory()
        .for_(File::folder, &child)
        .for_(File::user, &full)
        .state(|file, _| file.size(15))
        .trashed()
        .create()
        .await?;
    db::query!(
        "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by) \
         VALUES ({trashed.id}, 1, 5, 'x', 'versions/x', {full.id})"
    )
    .insert()
    .await?;
    // Factories write no usage; the drive got its quota row when it was created.
    QuotaService::adjust_account(QuotaAccount::Drive(drive.id), 80).await?;
    QuotaService::set_quota(roomy.id, 50).await?;
    QuotaService::set_quota(full.id, 29).await?;

    let refused = move_folder(&app, &admin, &moved, home.id).await;
    refused.assert_status(413);
    assert!(refused.json().get("data").is_none());
    assert_eq!(parent_of(&moved).await?, Some(root.id));
    for user in [&roomy, &full] {
        assert_eq!(QuotaService::usage(user.id).await?.used_bytes, 0);
    }
    assert_eq!(QuotaService::drive_usage(drive.id).await?.used_bytes, 80);

    QuotaService::set_quota(full.id, 30).await?;
    move_folder(&app, &admin, &moved, home.id).await.assert_ok();
    assert_eq!(QuotaService::usage(full.id).await?.used_bytes, 30);
    assert_usage_matches(&[&roomy, &full], &[drive.id]).await?;

    QuotaService::set_quota(full.id, 0).await?;
    move_folder(&app, &admin, &empty, home.id).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn a_file_keeps_its_versions_usage_and_a_stale_move_is_refused(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let owner = User::factory().create().await?;
    let home = support::root_folder().await?;
    let file = File::factory()
        .for_(File::folder, &home)
        .for_(File::user, &owner)
        .state(|file, _| file.size(10))
        .create()
        .await?;
    db::query!(
        "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by) \
         VALUES ({file.id}, 1, 5, 'x', 'versions/x', {owner.id})"
    )
    .insert()
    .await?;
    let first = support::shared_drive(&admin, "First").await?;
    let second = support::shared_drive(&admin, "Second").await?;
    let move_file = async |folder_id: u64, base: i64| {
        app.post("/api/v1/file/update")
            .acting_as(&admin)
            .json(json!({ "id": file.id, "name": file.name, "folder_id": folder_id, "base_version": base }))
            .await
    };

    move_file(first.root_folder_id, file.version + 1)
        .await
        .assert_status(409);
    assert_eq!(File::find_or_fail(file.id).await?.folder_id, home.id);

    move_file(first.root_folder_id, file.version).await.assert_ok();
    assert_eq!(QuotaService::drive_usage(first.id).await?.used_bytes, 15);
    move_file(second.root_folder_id, file.version + 1).await.assert_ok();
    assert_eq!(QuotaService::drive_usage(second.id).await?.used_bytes, 15);
    assert_usage_matches(&[&owner], &[first.id, second.id]).await?;
    Ok(())
}

#[laravel::test]
async fn members_of_the_new_parent_get_their_role_on_the_whole_subtree(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let member = User::factory().create().await?;
    let home = support::root_folder().await?;
    let moved = Folder::factory().child_of(&home).authored(&admin).create().await?;
    let child = Folder::factory().child_of(&moved).authored(&admin).create().await?;
    let target = Folder::factory().child_of(&home).authored(&admin).create().await?;
    target.assign_roles_to_user(&member, "editor").await?;

    move_folder(&app, &admin, &moved, target.id).await.assert_ok();
    for folder in [&moved, &child] {
        assert!(folder.has_role(&member, "editor").await?, "folder {}", folder.id);
    }
    Ok(())
}

#[laravel::test]
async fn roles_inherited_from_the_old_parent_are_dropped(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let member = User::factory().create().await?;
    let home = support::root_folder().await?;
    let source = Folder::factory().child_of(&home).authored(&admin).create().await?;
    let moved = Folder::factory().child_of(&source).authored(&admin).create().await?;
    let child = Folder::factory().child_of(&moved).authored(&admin).create().await?;
    source.assign_roles_to_user(&member, "viewer").await?;
    let target = Folder::factory().child_of(&home).authored(&admin).create().await?;

    move_folder(&app, &admin, &moved, target.id).await.assert_ok();
    for folder in [&moved, &child] {
        assert!(!folder.has_role(&member, "viewer").await?, "folder {}", folder.id);
    }
    assert!(source.has_role(&member, "viewer").await?);
    Ok(())
}

#[laravel::test]
async fn other_roles_and_the_movers_access_survive_a_move(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let (mover, direct, both) = (
        User::factory().create().await?,
        User::factory().create().await?,
        User::factory().create().await?,
    );
    let home = support::root_folder().await?;
    let source = Folder::factory().child_of(&home).authored(&mover).create().await?;
    let moved = Folder::factory().child_of(&source).authored(&mover).create().await?;
    let target = Folder::factory().child_of(&home).authored(&admin).create().await?;
    // `direct` is a viewer of the old parent but an editor of the moved folder itself.
    source.assign_roles_to_user(&direct, "viewer").await?;
    moved.assign_roles_to_user(&direct, "editor").await?;
    // `both` has the same role on the old and the new parent.
    source.assign_roles_to_user(&both, "viewer").await?;
    target.assign_roles_to_user(&both, "viewer").await?;
    target.assign_roles_to_user(&mover, "editor").await?;

    move_folder(&app, &mover, &moved, target.id).await.assert_ok();
    assert!(moved.has_role(&mover, "admin").await?);
    assert!(moved.has_role(&direct, "editor").await?);
    assert!(!moved.has_role(&direct, "viewer").await?);
    assert!(moved.has_role(&both, "viewer").await?);
    Ok(())
}

#[laravel::test]
async fn a_move_out_of_home_keeps_direct_shares(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let member = User::factory().create().await?;
    let home = support::root_folder().await?;
    let moved = Folder::factory().child_of(&home).authored(&admin).create().await?;
    let target = Folder::factory().child_of(&home).authored(&admin).create().await?;
    moved.assign_roles_to_user(&member, "viewer").await?;

    move_folder(&app, &admin, &moved, target.id).await.assert_ok();
    assert!(moved.has_role(&member, "viewer").await?);
    Ok(())
}
