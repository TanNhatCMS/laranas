//! Property test: the trash purge only deletes items past the retention window
//! (Requirements 9.5, 9.9).
//!
//! Runs the real `TrashPurger::run` with an injected fixed `Clock` against an
//! in-process SQLite database migrated with the application's migrations and a
//! faked `local` storage disk, the same approach as
//! `file_version_retention_prop.rs`. Postgres is not used.
//!
//! Each case creates soft-deleted files (with stored content and versions),
//! soft-deleted folders, and live files, with `deleted_at` placed around the
//! 30-day boundary. After a run:
//! - every item deleted more than 30 days before "now" is gone, together with
//!   its stored object and its File_Versions (rows and objects);
//! - every item deleted exactly 30 days ago or less stays in the trash with
//!   its content and versions untouched;
//! - live files are untouched.

use app::models::File;
use app::services::file_versions::{FileVersionService, version_storage_path};
use app::services::trash_purge::{Clock, TRASH_RETENTION_DAYS, TrashPurger};
use laravel::db::{self, col, values};
use laravel::storage::{self, Bytes};
use laravel::time::Timestamp;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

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
enum Kind {
    File,
    Folder,
}

#[derive(Debug, Clone)]
struct Item {
    kind: Kind,
    /// `None` = live (not deleted). `Some(d)` = deleted `30 days + d seconds`
    /// before now, so the item is past the window iff `d > 0`.
    offset: Option<i64>,
    /// File_Versions to attach (files only).
    versions: usize,
}

fn offset() -> impl Strategy<Value = Option<i64>> {
    prop_oneof![
        1 => Just(None),
        2 => prop_oneof![Just(-1i64), Just(0), Just(1)].prop_map(Some),
        4 => (-5 * DAY..=5 * DAY).prop_map(Some),
    ]
}

fn item() -> impl Strategy<Value = Item> {
    (
        prop_oneof![3 => Just(Kind::File), 1 => Just(Kind::Folder)],
        offset(),
        0usize..=3,
    )
        .prop_map(|(kind, offset, versions)| Item {
            kind,
            offset: if kind == Kind::Folder && offset.is_none() {
                Some(-DAY)
            } else {
                offset
            },
            versions: if kind == Kind::File { versions } else { 0 },
        })
}

fn cases() -> Vec<Vec<Item>> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = proptest::collection::vec(item(), 1..=6);
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/trash-purge-window");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "trash-purge-window-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<i64> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Purge', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<i64>()
        .await?
        .expect("user id"))
}

async fn insert_folder(name: &str) -> laravel::Result<i64> {
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("folder id"))
}

async fn insert_file(name: &str, path: &str, size: i64, folder_id: i64, user_id: i64) -> laravel::Result<i64> {
    let size_text = size.to_string();
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
         VALUES ({name}, {path}, 'file', {size_text}, {folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("file id"))
}

async fn soft_delete(table: &str, id: i64, offset: i64) -> laravel::Result<()> {
    let deleted_at = Timestamp::from_second(NOW - TRASH_RETENTION_DAYS * DAY - offset).expect("timestamp");
    db::table(table)
        .filter(col("id").eq(id))
        .update(values! { deleted_at: deleted_at })
        .await?;
    Ok(())
}

struct Created {
    item: Item,
    id: i64,
    /// Live object path (files only).
    path: String,
    version_numbers: Vec<i64>,
}

impl Created {
    fn expired(&self) -> bool {
        self.item.offset.is_some_and(|d| d > 0)
    }
}

async fn check_case(items: &[Item]) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let user_id = insert_user().await.map_err(e)?;
    let parent = insert_folder(&format!("parent-{}", uuid::Uuid::new_v4()))
        .await
        .map_err(e)?;

    let mut created = Vec::new();
    for item in items {
        let unique = uuid::Uuid::new_v4();
        let (id, path, version_numbers) = match item.kind {
            Kind::Folder => (
                insert_folder(&format!("trashed-{unique}")).await.map_err(e)?,
                String::new(),
                vec![],
            ),
            Kind::File => {
                let path = format!("files/{unique}.bin");
                let body = format!("content-{unique}").into_bytes();
                storage::put(&path, Bytes::from(body.clone())).await.map_err(e)?;
                let id = insert_file(&format!("file-{unique}"), &path, body.len() as i64, parent, user_id)
                    .await
                    .map_err(e)?;
                let mut numbers = Vec::new();
                for n in 1..=item.versions as i64 {
                    let vpath = version_storage_path(id, n);
                    storage::put(&vpath, Bytes::from(format!("v{n}").into_bytes()))
                        .await
                        .map_err(e)?;
                    db::query!(
                        "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by) \
                         VALUES ({id}, {n}, '2', 'hash', {vpath}, {user_id})"
                    )
                    .insert()
                    .await
                    .map_err(e)?;
                    numbers.push(n);
                }
                (id, path, numbers)
            }
        };
        if let Some(d) = item.offset {
            let table = if item.kind == Kind::File { "files" } else { "folders" };
            soft_delete(table, id, d).await.map_err(e)?;
        }
        created.push(Created {
            item: item.clone(),
            id,
            path,
            version_numbers,
        });
    }

    let report = TrashPurger::run(&FixedClock(Timestamp::from_second(NOW).expect("now")))
        .await
        .map_err(|err| format!("run: {err:?}"))?;
    if !report.failed_files.is_empty() || !report.failed_folders.is_empty() {
        return Err(format!("unexpected failures: {report:?}"));
    }

    for c in &created {
        let expired = c.expired();
        match c.item.kind {
            Kind::Folder => {
                let exists = app::models::Folder::find_with_trashed(c.id).await.map_err(e)?.is_some();
                if exists == expired {
                    return Err(format!("folder {} expired={expired} but exists={exists}", c.id));
                }
                if report.purged_folders.contains(&c.id) != expired {
                    return Err(format!("folder {} report mismatch (expired={expired})", c.id));
                }
            }
            Kind::File => {
                let exists = File::find_with_trashed(c.id).await.map_err(e)?.is_some();
                if exists == expired {
                    return Err(format!("file {} expired={expired} but exists={exists}", c.id));
                }
                if report.purged_files.contains(&c.id) != expired {
                    return Err(format!("file {} report mismatch (expired={expired})", c.id));
                }
                let object = storage::exists(&c.path).await.map_err(e)?;
                if object == expired {
                    return Err(format!("file {} expired={expired} but object exists={object}", c.id));
                }
                let rows = FileVersionService::list(c.id).await.map_err(e)?.len();
                let want_rows = if expired { 0 } else { c.version_numbers.len() };
                if rows != want_rows {
                    return Err(format!("file {} has {rows} version rows, expected {want_rows}", c.id));
                }
                for n in &c.version_numbers {
                    let present = storage::exists(&version_storage_path(c.id, *n)).await.map_err(e)?;
                    if present == expired {
                        return Err(format!(
                            "file {} version {n} object exists={present}, expired={expired}",
                            c.id
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 25: Trash purge deletes only items past the retention window
#[test]
fn trash_purge_deletes_only_items_past_the_retention_window() {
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
