//! Thumbnails on a Storage_Disk (`MEDIA_DISK=disk_<id>`): where they are written, the guards on
//! deleting or disabling that disk, and moving them with a disk migration.
mod support;

use app::models::{DiskMigration, File, StorageDisk, THUMBNAIL_COLLECTION, User};
use app::services::default_disk_seed::ensure_default_disk;
use app::services::disk_migration::DiskMigrationService;
use app::services::disk_registry::{DiskError, DiskRegistry, UpdateDiskInput, framework_disk, framework_disk_name};
use app::services::media_disks;
use app::services::thumbnails::ThumbnailService;
use laravel::storage;
use laravel::testing::prelude::*;
use spatie_medialibrary::{Media, MediaLibrary};

const DEFAULT_DISK: &str = "local";

/// What `MEDIA_DISK=<name>` does at boot; the disk id is only known inside the test.
fn use_media_disk(app: &Application, name: &str) {
    let mut library = media_disks::library(app.config());
    library.config.disk = name.to_string();
    app.swap(library);
}

fn png() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(8, 8)
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("encode png");
    out.into_inner()
}

async fn image_on(disk: &StorageDisk) -> laravel::Result<File> {
    let path = format!("files/{}.png", uuid::Uuid::new_v4());
    let file = File::factory().image().with_path(path).on_disk(disk).create().await?;
    support::put_content(&file, &png()).await?;
    Ok(file)
}

async fn thumbnail_of(file: &File) -> laravel::Result<Option<Media>> {
    let library = laravel::resolve::<MediaLibrary>().await?;
    let owner = File::media_owner_for(file.id)?;
    Ok(library.get_first_media(&owner, THUMBNAIL_COLLECTION).await?)
}

async fn thumbnail_on(disk: &StorageDisk) -> laravel::Result<(File, Media)> {
    let file = image_on(disk).await?;
    ThumbnailService::generate(file.id).await?;
    let media = thumbnail_of(&file).await?.expect("thumbnail");
    assert_eq!(media.disk, framework_disk_name(disk.id));
    Ok((file, media))
}

async fn migrate(source: &StorageDisk, target: &StorageDisk) -> laravel::Result<DiskMigration> {
    let id = {
        let _queue = laravel::queue::fake();
        DiskMigrationService::create(source.id, target.id)
            .await
            .map_err(|err| laravel::Error::msg(err.to_string()))?
            .id
    };
    DiskMigrationService::run(id).await?;
    Ok(DiskMigration::find(id).await?.expect("migration"))
}

#[laravel::test]
async fn thumbnails_are_stored_on_the_configured_storage_disk_and_served(app: Application) -> laravel::Result<()> {
    let _local = storage::fake(DEFAULT_DISK)?;
    let disk = support::local_disk().await?;
    use_media_disk(&app, &framework_disk_name(disk.id));

    let (file, media) = thumbnail_on(&disk).await?;

    assert!(framework_disk(&disk)?.exists(&media.original_path).await?);
    assert!(!storage::exists(&media.original_path).await?);
    let admin = User::factory().admin().create().await?;
    let res = app
        .post("/api/v1/file/thumbnail")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await;
    res.assert_ok();
    res.assert_header("content-type", "image/png");
    Ok(())
}

#[laravel::test]
async fn thumbnails_fall_back_to_the_default_disk_when_the_storage_disk_cannot_hold_them(
    app: Application,
) -> laravel::Result<()> {
    let _local = storage::fake(DEFAULT_DISK)?;
    let source = support::local_disk().await?;
    let unusable = [
        StorageDisk::factory().disabled().create().await?.id,
        StorageDisk::factory().read_only().create().await?.id,
        StorageDisk::factory().offline().create().await?.id,
        StorageDisk::factory().cache().create().await?.id,
        StorageDisk::factory().sftp().create().await?.id,
        i64::MAX as u64,
    ];
    for id in unusable {
        use_media_disk(&app, &framework_disk_name(id));
        let file = image_on(&source).await?;
        ThumbnailService::generate(file.id).await?;
        let media = thumbnail_of(&file).await?.expect("thumbnail");
        assert_eq!(media.disk, DEFAULT_DISK, "disk {id}");
        assert!(storage::exists(&media.original_path).await?);
    }
    Ok(())
}

#[laravel::test]
async fn a_disk_with_thumbnails_cannot_be_deleted_or_disabled(app: Application) -> laravel::Result<()> {
    let _local = storage::fake(DEFAULT_DISK)?;
    let (files, thumbs) = (support::local_disk().await?, support::local_disk().await?);
    use_media_disk(&app, &framework_disk_name(thumbs.id));
    let (file, media) = thumbnail_on_other(&files, &thumbs).await?;

    assert!(matches!(
        DiskRegistry::delete(thumbs.id).await,
        Err(DiskError::HasThumbnails(1))
    ));
    let disable = || UpdateDiskInput {
        is_enabled: Some(false),
        ..UpdateDiskInput::default()
    };
    assert!(matches!(
        DiskRegistry::update(None, thumbs.id, disable()).await,
        Err(DiskError::HasThumbnails(1))
    ));
    let admin = User::factory().admin().create().await?;
    app.post("/api/v1/admin/disks/delete")
        .acting_as(&admin)
        .json(json!({ "disk_id": thumbs.id }))
        .await
        .assert_status(409);

    ThumbnailService::forget_media(&[file.id]).await?;
    assert!(!framework_disk(&thumbs)?.exists(&media.original_path).await?);
    assert!(DiskRegistry::update(None, thumbs.id, disable()).await.is_ok());
    assert!(DiskRegistry::delete(thumbs.id).await.is_ok());
    Ok(())
}

async fn thumbnail_on_other(files: &StorageDisk, thumbs: &StorageDisk) -> laravel::Result<(File, Media)> {
    let file = image_on(files).await?;
    ThumbnailService::generate(file.id).await?;
    let media = thumbnail_of(&file).await?.expect("thumbnail");
    assert_eq!(media.disk, framework_disk_name(thumbs.id));
    Ok((file, media))
}

#[laravel::test]
async fn a_disk_migration_moves_the_thumbnails_of_the_source(app: Application) -> laravel::Result<()> {
    let _local = storage::fake(DEFAULT_DISK)?;
    let (source, target) = (support::local_disk().await?, support::local_disk().await?);
    use_media_disk(&app, &framework_disk_name(source.id));
    let (file, before) = thumbnail_on(&source).await?;
    let old = framework_disk(&source)?.get(&before.original_path).await?;

    let done = migrate(&source, &target).await?;

    assert_eq!(
        (done.status.as_str(), done.moved_files, done.failed_files),
        ("completed", 1, 0)
    );
    let after = thumbnail_of(&file).await?.expect("thumbnail");
    assert_eq!(after.disk, framework_disk_name(target.id));
    assert_eq!(framework_disk(&target)?.get(&after.original_path).await?, old);
    assert!(!framework_disk(&source)?.exists(&before.original_path).await?);
    let disable = UpdateDiskInput {
        is_enabled: Some(false),
        ..UpdateDiskInput::default()
    };
    assert!(DiskRegistry::update(None, source.id, disable).await.is_ok());
    Ok(())
}

#[laravel::test]
async fn migrating_to_a_remote_disk_puts_thumbnails_on_the_default_disk(app: Application) -> laravel::Result<()> {
    let _local = storage::fake(DEFAULT_DISK)?;
    let (files, thumbs) = (support::local_disk().await?, support::local_disk().await?);
    let remote = StorageDisk::factory().sftp().create().await?;
    use_media_disk(&app, &framework_disk_name(thumbs.id));
    let (file, _) = thumbnail_on_other(&files, &thumbs).await?;

    let done = migrate(&thumbs, &remote).await?;

    assert_eq!(done.status, "completed");
    let after = thumbnail_of(&file).await?.expect("thumbnail");
    assert_eq!(after.disk, DEFAULT_DISK);
    assert!(storage::exists(&after.original_path).await?);
    Ok(())
}

#[laravel::test]
async fn migrating_a_thumbnail_whose_object_is_gone_drops_its_row(app: Application) -> laravel::Result<()> {
    let _local = storage::fake(DEFAULT_DISK)?;
    let (files, thumbs, target) = (
        support::local_disk().await?,
        support::local_disk().await?,
        support::local_disk().await?,
    );
    use_media_disk(&app, &framework_disk_name(thumbs.id));
    let (file, media) = thumbnail_on_other(&files, &thumbs).await?;
    framework_disk(&thumbs)?.delete(&media.original_path).await?;

    let done = migrate(&thumbs, &target).await?;

    assert_eq!(done.status, "completed");
    assert!(
        thumbnail_of(&file).await?.is_none(),
        "the next view queues a new thumbnail"
    );
    Ok(())
}

#[laravel::test]
async fn thumbnails_that_cannot_be_read_fail_the_migration_and_stay(app: Application) -> laravel::Result<()> {
    let _local = storage::fake(DEFAULT_DISK)?;
    let (files, thumbs, target) = (
        support::local_disk().await?,
        support::local_disk().await?,
        support::local_disk().await?,
    );
    use_media_disk(&app, &framework_disk_name(thumbs.id));
    let (file, media) = thumbnail_on_other(&files, &thumbs).await?;
    laravel::db::query!("UPDATE storage_disks SET health_status = 'offline' WHERE id = {thumbs.id}")
        .update()
        .await?;

    let done = migrate(&thumbs, &target).await?;

    assert_eq!((done.status.as_str(), done.failed_files), ("failed", 1));
    assert_eq!(thumbnail_of(&file).await?.expect("thumbnail").id, media.id);
    Ok(())
}

async fn default_disk() -> laravel::Result<StorageDisk> {
    ensure_default_disk().await?;
    StorageDisk::query()
        .filter(StorageDisk::is_default.eq(true))
        .first_or_fail()
        .await
}

/// With `MEDIA_DISK` unset the row names `FILESYSTEM_DISK`, not `disk_<id>`.
#[laravel::test]
async fn thumbnails_of_the_default_disk_block_disabling_and_move_with_a_migration(
    _app: Application,
) -> laravel::Result<()> {
    let _local = storage::fake(DEFAULT_DISK)?;
    let default = default_disk().await?;
    let (files, target) = (support::local_disk().await?, support::local_disk().await?);
    let file = image_on(&files).await?;
    ThumbnailService::generate(file.id).await?;
    let before = thumbnail_of(&file).await?.expect("thumbnail");
    assert_eq!(before.disk, DEFAULT_DISK);

    let disable = UpdateDiskInput {
        is_enabled: Some(false),
        ..UpdateDiskInput::default()
    };
    assert!(matches!(
        DiskRegistry::update(None, default.id, disable).await,
        Err(DiskError::HasThumbnails(1))
    ));

    let done = migrate(&default, &target).await?;

    assert_eq!(done.status, "completed");
    let after = thumbnail_of(&file).await?.expect("thumbnail");
    assert_eq!(after.disk, framework_disk_name(target.id));
    assert!(framework_disk(&target)?.exists(&after.original_path).await?);
    assert!(!storage::exists(&before.original_path).await?);
    Ok(())
}

#[laravel::test]
async fn migrating_the_default_disk_to_a_remote_disk_leaves_its_thumbnails(_app: Application) -> laravel::Result<()> {
    let _local = storage::fake(DEFAULT_DISK)?;
    let default = default_disk().await?;
    let files = support::local_disk().await?;
    let remote = StorageDisk::factory().sftp().create().await?;
    let file = image_on(&files).await?;
    ThumbnailService::generate(file.id).await?;
    let before = thumbnail_of(&file).await?.expect("thumbnail");

    let done = migrate(&default, &remote).await?;

    assert_eq!(done.status, "completed");
    assert_eq!(thumbnail_of(&file).await?.expect("thumbnail").id, before.id);
    assert!(storage::exists(&before.original_path).await?);
    Ok(())
}
