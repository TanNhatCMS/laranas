//! Shared helpers for the integration tests. Each `tests/*.rs` file is its own
//! crate and pulls this in with `mod support;` (a directory module is not a test
//! target; Cargo only auto-detects `tests/*.rs` and `tests/*/main.rs`).
//!
//! # How a test is written (skill `testing-laravel-rust-apps`)
//!
//! ```ignore
//! mod support;
//! use app::models::{File, User};
//! use laravel::testing::prelude::*;
//!
//! #[laravel::test]
//! async fn name(app: Application) -> laravel::Result<()> {
//!     let owner = User::factory().admin().create().await?;       // named state
//!     let file = File::factory().for_(File::user, &owner).create().await?;
//!     app.post("/api/v1/...").acting_as(&owner).json(json!({ .. })).await.assert_ok();
//!     app.assert_database_has("file_stars", json!({ "user_id": owner.id })).await;
//!     Ok(())
//! }
//! ```
//!
//! * Postgres comes from `.env.testing`; `src/testing.rs` has `refresh_database()`
//!   and `seed_once(seeders::roles)`, so every test runs in a transaction that is
//!   rolled back and starts with the roles `admin` and `manager`. No cleanup code,
//!   no per-test SQLite file, no `scope`/runtime boilerplate.
//! * Data comes from factories and named states in `src/models/*.rs`
//!   (`User::factory().admin()`, `Folder::factory().root()`, `.child_of(&f)`,
//!   `.trashed()`, `File::factory().for_(File::folder, &f)`, `StorageDisk::factory().local(path)`...).
//!   Things that are not models (shared drives, versions, stars, comments) go
//!   through the helpers below, which call the app's real services.
//! * Never assert a hardcoded id (sequences survive rollbacks). Use `model.id`.
//! * The Home folder is not seeded: create it with `Folder::factory().root()`. Do not
//!   assume it has id 1 (`SharedDriveService::create` looks up id 1 and, if absent,
//!   creates the drive root at the top level).
//! * Send requests as a user with `app.post(..).acting_as(&user)` (the method is on the request builder); assert with
//!   `assert_database_has/missing/count/empty`, `assert_model_exists/missing`.
//! * Property tests: draw the cases with a `TestRunner` (`new_tree(..).current()`) *outside*
//!   the test body, then loop over them inside the single `#[laravel::test]`. The whole
//!   loop shares one rolled-back transaction, so each case must create its own rows
//!   (factories do) and assert on rows it owns, never on table totals. Proptest's
//!   shrinking is not used (a failure reports the case index and the case).
//! * Time: `app.freeze_time()`, `app.travel(..)`; queues/mail/events: `queue::fake()` etc.
//!   bound to a named variable.
//!
//! Not converted on purpose (see AGENTS.md "Testing"): tests of migrations on an old schema,
//! concurrency/race tests (need several connections, so no single transaction), pure-function
//! tests, and the permissions metadata/static tests (p55, p56-p65, `permissions_config`).
#![allow(dead_code)]

pub mod single_writer;

use std::path::PathBuf;

use app::models::{File, Folder, StorageDisk, User};
use app::services::comments::{CommentService, CommentView};
use app::services::drive_views::DriveViews;
use app::services::file_disk;
use app::services::file_versions::{FileVersion, FileVersionService};
use app::services::share_links::ShareableKind;
use app::services::shared_drives::{SharedDrive, SharedDriveService};
use laravel::storage::Bytes;

/// Versions kept per file by the helpers; high enough that retention never kicks in.
const VERSION_LIMIT: usize = 1000;

fn fail(context: &str, error: impl std::fmt::Debug) -> laravel::Error {
    laravel::Error::msg(format!("{context}: {error:?}"))
}

/// The Home folder (no parent). Its id is whatever the sequence gives.
pub async fn root_folder() -> laravel::Result<Folder> {
    Folder::factory().root().create().await
}

/// A user holding the global role `"admin"`, `"manager"` or `"member"` (no role row).
pub async fn user_with_role(role: &str) -> laravel::Result<User> {
    match role {
        "admin" => User::factory().admin().create().await,
        "manager" => User::factory().manager().create().await,
        "member" => User::factory().member().create().await,
        other => Err(laravel::Error::msg(format!("unknown global role {other:?}"))),
    }
}

/// A fresh directory under `target/test-scratch`, for local disks and files.
pub fn scratch_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/test-scratch")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

/// A `local` Storage_Disk whose `mount_path` is a fresh scratch directory.
pub async fn local_disk() -> laravel::Result<StorageDisk> {
    let path = scratch_dir();
    StorageDisk::factory()
        .local(path.to_string_lossy().into_owned())
        .create()
        .await
}

/// Shared drive created by the real service (`owner` becomes its admin).
pub async fn shared_drive(owner: &User, name: &str) -> laravel::Result<SharedDrive> {
    SharedDriveService::create(name, owner)
        .await
        .map_err(|e| fail("shared_drive", e))
}

/// Writes `bytes` as the live content of `file` (at `file.path` on its disk).
pub async fn put_content(file: &File, bytes: &[u8]) -> laravel::Result<()> {
    let path = file.path.clone().unwrap_or_default();
    file_disk::put(file.disk_id, &path, Bytes::copy_from_slice(bytes))
        .await
        .map_err(|e| fail("put_content", e))
}

/// Replaces the content of `file` with `bytes` through `FileVersionService::replace`: the
/// old content becomes a new version. Returns that newest version. The file needs live
/// content first (`put_content`).
pub async fn file_version(file: &File, bytes: &[u8]) -> laravel::Result<FileVersion> {
    FileVersionService::replace(file, Bytes::copy_from_slice(bytes), file.user_id, VERSION_LIMIT)
        .await
        .map_err(|e| fail("file_version", e))?;
    FileVersionService::list(file.id)
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::Error::msg("file_version: no version was written"))
}

/// Stars `file` for `user` (idempotent, like the API).
pub async fn star(user: &User, file: &File) -> laravel::Result<()> {
    DriveViews::star(user.id, ShareableKind::File, file.id).await
}

/// Stars `folder` for `user`.
pub async fn star_folder(user: &User, folder: &Folder) -> laravel::Result<()> {
    DriveViews::star(user.id, ShareableKind::Folder, folder.id).await
}

/// Comment on `file` through the service (parses `@mentions`).
pub async fn comment(author: &User, file: &File, body: &str) -> laravel::Result<CommentView> {
    CommentService::post(author, file, body)
        .await
        .map_err(|e| fail("comment", e))
}
