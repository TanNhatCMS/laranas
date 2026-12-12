//! `Folder::home()` finds Home by what it is (live root named `Home`), not by id 1.
//! Shared drive creation and placement must follow the same Home when its id is not 1.
mod support;

use app::models::{Folder, StorageDisk};
use app::services::placement::{choose_disk, store_rule};
use laravel::testing::prelude::*;

/// A trashed Home and a few other roots first, so the real Home gets an id above 1.
async fn home_with_id_not_one() -> laravel::Result<Folder> {
    Folder::factory().root().trashed().create().await?;
    Folder::factory().create().await?;
    Folder::factory().create().await?;
    let home = support::root_folder().await?;
    assert_ne!(home.id, 1);
    Ok(home)
}

#[laravel::test]
async fn home_is_none_without_a_home_folder(_app: Application) -> laravel::Result<()> {
    Folder::factory().create().await?; // a root, but not named Home
    assert!(Folder::home().await?.is_none());
    assert!(Folder::home_id().await?.is_none());
    Ok(())
}

#[laravel::test]
async fn home_finds_the_live_root_named_home(_app: Application) -> laravel::Result<()> {
    let home = home_with_id_not_one().await?;
    // A child that happens to be called Home is not a root.
    Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Home"))
        .create()
        .await?;

    let found = Folder::home().await?.expect("home");
    assert_eq!(found.id, home.id);
    assert_eq!(Folder::home_id().await?, Some(home.id));
    Ok(())
}

#[laravel::test]
async fn shared_drive_root_is_created_under_home(_app: Application) -> laravel::Result<()> {
    let home = home_with_id_not_one().await?;
    let owner = support::user_with_role("admin").await?;

    let drive = support::shared_drive(&owner, "Team").await?;
    let root = Folder::find(drive.root_folder_id).await?.expect("drive root");
    assert_eq!(root.folder_id, Some(home.id));
    // The drive root is not a root, so it never passes for Home.
    assert_eq!(Folder::home_id().await?, Some(home.id));
    Ok(())
}

#[laravel::test]
async fn choose_disk_treats_the_found_home_as_the_parent_of_roots(_app: Application) -> laravel::Result<()> {
    let home = home_with_id_not_one().await?;
    let owner = support::user_with_role("admin").await?;
    let by_folder = support::local_disk().await?;
    let by_drive = support::local_disk().await?;

    // Rule on a plain root folder under Home, file two levels down.
    let top = Folder::factory().child_of(&home).create().await?;
    let leaf = Folder::factory().child_of(&top).create().await?;
    store_rule(Some(top.id), None, by_folder.id).await.expect("folder rule");
    assert_eq!(choose_disk(leaf.id).await?.id, by_folder.id);

    // Rule on a shared drive: the drive root sits directly under Home.
    let drive = support::shared_drive(&owner, "Team").await?;
    let inner = Folder::factory()
        .child_of(&Folder::find(drive.root_folder_id).await?.unwrap())
        .create()
        .await?;
    store_rule(None, Some(drive.id), by_drive.id).await.expect("drive rule");
    assert_eq!(choose_disk(inner.id).await?.id, by_drive.id);

    // Nothing leaks to the default disk's rule-less folders.
    let other = Folder::factory().child_of(&home).create().await?;
    let default = StorageDisk::query()
        .filter(StorageDisk::is_default.eq(true))
        .first()
        .await?
        .expect("default disk");
    assert_eq!(choose_disk(other.id).await?.id, default.id);
    Ok(())
}
