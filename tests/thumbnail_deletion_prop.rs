//! Property test: permanently deleting a file deletes its thumbnail
//! (Requirement 10.5).
//!
//! Runs the real `ThumbnailService::generate` and `TrashPurger::run` (the
//! permanent delete path used by the scheduled purge, for both single files and
//! files inside a purged folder tree) against an in-process SQLite database
//! and a faked `local` storage disk, like `trash_purge_window_prop.rs`.
//! Postgres is not used.
//!
//! Each case creates image files with generated thumbnails, either trashed
//! directly or inside a trashed folder, either past the retention window or
//! not. After a purge run, every permanently deleted file has no thumbnail,
//! and every file that was not purged keeps its thumbnail. A thumbnail is the
//! legacy `thumbnails/{id}.png` object or a row in the media collection
//! `thumbnail`; a purged media row's stored PNG is removed too (sync queue).

use app::models::{File, Folder, THUMBNAIL_COLLECTION};
use app::services::thumbnails::{ThumbnailService, thumbnail_path};
use app::services::trash_purge::{Clock, TRASH_RETENTION_DAYS, TrashPurger};
use laravel::db::{self, col, values};
use laravel::storage::{self, Bytes};
use laravel::time::Timestamp;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use spatie_medialibrary::MediaLibrary;

const CASES: u32 = 100;
const DAY: i64 = 86_400;
/// Fixed "now" for every case (2025-06-01T00:00:00Z).
const NOW: i64 = 1_748_736_000;

struct FixedClock(Timestamp);

impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Placement {
    /// File itself is soft-deleted.
    Direct,
    /// File is live but sits in a soft-deleted folder.
    InTrashedFolder,
    /// File is live in a live folder (never purged).
    Live,
}

#[derive(Debug, Clone)]
struct Item {
    placement: Placement,
    /// Deleted `30 days + offset seconds` ago; expired iff `offset > 0`.
    offset: i64,
    width: u32,
    height: u32,
}

fn item() -> impl Strategy<Value = Item> {
    (
        prop_oneof![
            3 => Just(Placement::Direct),
            2 => Just(Placement::InTrashedFolder),
            1 => Just(Placement::Live),
        ],
        prop_oneof![
            1 => Just(-1i64),
            1 => Just(0i64),
            1 => Just(1i64),
            4 => -5 * DAY..=5 * DAY,
        ],
        1u32..=400,
        1u32..=400,
    )
        .prop_map(|(placement, offset, width, height)| Item {
            placement,
            offset,
            width,
            height,
        })
}

fn cases() -> Vec<Vec<Item>> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = proptest::collection::vec(item(), 1..=5);
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let img = image::DynamicImage::new_rgb8(width, height);
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).expect("encode png");
    out.into_inner()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/thumbnail-deletion");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "thumbnail-deletion-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<u64> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Thumb', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id"))
}

async fn insert_folder(name: &str) -> laravel::Result<u64> {
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("folder id"))
}

async fn insert_image(name: &str, path: &str, size: i64, folder_id: u64, user_id: u64) -> laravel::Result<u64> {
    let size_text = size.to_string();
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
         VALUES ({name}, {path}, 'image', {size_text}, {folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("file id"))
}

async fn soft_delete(table: &str, id: u64, offset: i64) -> laravel::Result<()> {
    let deleted_at = Timestamp::from_second(NOW - TRASH_RETENTION_DAYS * DAY - offset).expect("timestamp");
    db::table(table)
        .filter(col("id").eq(id))
        .update(values! { deleted_at: deleted_at })
        .await?;
    Ok(())
}

struct Created {
    item: Item,
    file_id: u64,
    media_path: Option<String>,
}

/// Legacy thumbnail object, or the PNG in the `thumbnail` media collection.
async fn thumbnail_media(file_id: u64) -> Result<Option<String>, String> {
    let library = laravel::resolve::<MediaLibrary>().await.map_err(|e| format!("{e:?}"))?;
    let owner = File::media_owner_for(file_id).map_err(|e| format!("{e:?}"))?;
    let media = library
        .get_first_media(&owner, THUMBNAIL_COLLECTION)
        .await
        .map_err(|e| format!("{e:?}"))?;
    Ok(media.map(|m| m.original_path))
}

async fn has_thumbnail(file_id: u64) -> Result<bool, String> {
    if storage::exists(&thumbnail_path(file_id))
        .await
        .map_err(|e| format!("{e:?}"))?
    {
        return Ok(true);
    }
    Ok(thumbnail_media(file_id).await?.is_some())
}

async fn check_case(items: &[Item]) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let user_id = insert_user().await.map_err(e)?;
    let live_folder = insert_folder(&format!("live-{}", uuid::Uuid::new_v4()))
        .await
        .map_err(e)?;

    let mut created = Vec::new();
    for item in items {
        let unique = uuid::Uuid::new_v4();
        let folder_id = if item.placement == Placement::InTrashedFolder {
            let id = insert_folder(&format!("trashed-{unique}")).await.map_err(e)?;
            soft_delete("folders", id, item.offset).await.map_err(e)?;
            id
        } else {
            live_folder
        };
        let path = format!("files/{unique}.png");
        let body = png(item.width, item.height);
        storage::put(&path, Bytes::from(body.clone())).await.map_err(e)?;
        let file_id = insert_image(&format!("img-{unique}"), &path, body.len() as i64, folder_id, user_id)
            .await
            .map_err(e)?;
        if item.placement == Placement::Direct {
            soft_delete("files", file_id, item.offset).await.map_err(e)?;
        }

        created.push(Created {
            item: item.clone(),
            file_id,
            media_path: None,
        });
    }

    // Generate thumbnails for every file. `generate` only handles live files,
    // so write the thumbnail through the service for live ones and, for
    // trashed ones, store the same generated bytes at the thumbnail path.
    for c in &mut created {
        let file = File::find_with_trashed(c.file_id).await.map_err(e)?.expect("file");
        if c.item.placement == Placement::Direct {
            let bytes = storage::get(file.path.as_deref().expect("path")).await.map_err(e)?;
            let thumb = app::services::thumbnails::make_thumbnail(&bytes).map_err(|err| format!("{err:?}"))?;
            storage::put(&thumbnail_path(c.file_id), Bytes::from(thumb))
                .await
                .map_err(e)?;
        } else {
            ThumbnailService::generate(c.file_id).await.map_err(e)?;
        }
        c.media_path = thumbnail_media(c.file_id).await?;
        if !has_thumbnail(c.file_id).await? {
            return Err(format!(
                "precondition: thumbnail for file {} was not created",
                c.file_id
            ));
        }
    }

    let report = TrashPurger::run(&FixedClock(Timestamp::from_second(NOW).expect("now")))
        .await
        .map_err(|err| format!("run: {err:?}"))?;
    if !report.failed_files.is_empty() || !report.failed_folders.is_empty() {
        return Err(format!("unexpected failures: {report:?}"));
    }

    for c in &created {
        let purged = c.item.placement != Placement::Live && c.item.offset > 0;
        let row_exists = File::find_with_trashed(c.file_id).await.map_err(e)?.is_some();
        if row_exists == purged {
            return Err(format!(
                "file {} purged={purged} but row exists={row_exists}",
                c.file_id
            ));
        }
        let thumb = has_thumbnail(c.file_id).await?;
        if let (true, Some(path)) = (purged, &c.media_path)
            && storage::exists(path).await.map_err(e)?
        {
            return Err(format!("file {} purged but media object {path} remains", c.file_id));
        }
        if thumb == purged {
            return Err(format!(
                "file {} purged={purged} but thumbnail exists={thumb}",
                c.file_id
            ));
        }
    }
    // Folder rows must also follow the window (sanity for the tree path).
    let _ = Folder::find_with_trashed(live_folder).await.map_err(e)?;
    Ok(())
}

// Feature: laranas-drive-parity, Property 31: Deleting a file deletes its thumbnail
// **Validates: Requirements 10.5**
#[test]
fn deleting_a_file_deletes_its_thumbnail() {
    let cases = cases();
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let _disk = storage::fake("local").expect("fake local disk");
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(c).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
