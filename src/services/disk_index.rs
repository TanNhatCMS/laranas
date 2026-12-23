//! Index what is already on a Storage_Disk (local, S3 or remote) and give it to a user.
//!
//! - Nothing is copied or moved: `files.path` is the path the file already has on the disk.
//! - The indexed directory becomes a folder under Home with a Placement_Rule to the disk
//!   (`disk_folders::create_root`); its subdirectories are mirrored below it. Folders come from
//!   files, so an empty directory is not created.
//! - Running it again on the same directory reuses that folder and only adds unknown files. With
//!   `reassign`, files that are already in the folder also change owner.
//! - The files count against the user's quota, but the quota never stops an index: an admin asked.
use std::collections::{HashMap, HashSet};

use laravel::db::{self, col, values};
use laravel::model::create;
use laravel::time::Timestamp;
use serde_json::json;

use crate::jobs::{ContentIndexJob, DiskIndexJob};
use crate::models::{DiskIndex, File, Folder, ROLES, StorageDisk, User};
use crate::services::activity_log::ActivityLogService;
use crate::services::changes::{ChangeAction, Changes};
use crate::services::disk_folders::{self, DiskFolderError};
use crate::services::disk_registry::{DiskHandle, is_remote_driver};
use crate::services::quota::QuotaService;
use crate::services::storage::StorageError;
use crate::services::upload_sessions::file_type_for_name;
use crate::services::{disk_usage, file_disk};

pub const ACTION_DISK_INDEXED: &str = "disk_indexed";

pub const STATUS_QUEUED: &str = "queued";
pub const STATUS_RUNNING: &str = "running";
pub const STATUS_CANCELLED: &str = "cancelled";
pub const STATUS_COMPLETED: &str = "completed";
pub const STATUS_FAILED: &str = "failed";

/// `files.name`, `files.path` and `folders.name` are VARCHAR(255).
const MAX_COLUMN_LEN: usize = 255;
/// Stops a link that points back at one of its parents from being walked forever.
const MAX_DEPTH: usize = 64;
const LIST_LIMIT: u64 = 20;
/// Housekeeping entries that NAS systems, Windows and macOS leave next to user files.
const IGNORED_NAMES: [&str; 8] = [
    "@eadir",
    "#recycle",
    "#snapshot",
    "$recycle.bin",
    "system volume information",
    "lost+found",
    "thumbs.db",
    "desktop.ini",
];

#[derive(Debug, thiserror::Error)]
pub enum DiskIndexError {
    #[error("Không tìm thấy ổ đĩa.")]
    DiskNotFound,
    #[error("Ổ đĩa đang tắt, không thể index.")]
    DiskDisabled,
    #[error("Không tìm thấy người dùng.")]
    UserNotFound,
    #[error("Không tìm thấy lượt index.")]
    NotFound,
    #[error("Đường dẫn thư mục không hợp lệ.")]
    InvalidPath,
    #[error("Thư mục trống hoặc không tồn tại trên ổ đĩa.")]
    Empty,
    #[error("Ổ đĩa này đang có một lượt index chưa xong.")]
    AlreadyActive,
    #[error("Lượt index đã kết thúc, không thể hủy.")]
    NotActive,
    #[error(
        "Thư mục này nằm trong thư mục đã index “{0}”. Hãy index lại thư mục đó, hoặc chia sẻ thư mục con cho người dùng."
    )]
    Covered(String),
    #[error("Thư mục đã index “{0}” đang ở trong thùng rác. Hãy khôi phục nó trước khi index lại.")]
    Trashed(String),
    #[error("Không đọc được ổ đĩa: {0}")]
    Unreadable(String),
    #[error("{0}")]
    Folder(DiskFolderError),
    #[error("{0}")]
    Storage(StorageError),
    #[error("{0}")]
    Db(laravel::Error),
}

impl From<laravel::Error> for DiskIndexError {
    fn from(err: laravel::Error) -> Self {
        Self::Db(err)
    }
}

impl From<DiskFolderError> for DiskIndexError {
    fn from(err: DiskFolderError) -> Self {
        match err {
            DiskFolderError::Db(err) => Self::Db(err),
            other => Self::Folder(other),
        }
    }
}

impl From<StorageError> for DiskIndexError {
    fn from(err: StorageError) -> Self {
        match err {
            StorageError::Other(err) => Self::Unreadable(err.to_string()),
            other => Self::Storage(other),
        }
    }
}

fn is_ignored(name: &str) -> bool {
    name.starts_with('.') || name.starts_with("~$") || IGNORED_NAMES.contains(&name.to_lowercase().as_str())
}

fn is_number(segment: &str) -> bool {
    !segment.is_empty() && segment.bytes().all(|b| b.is_ascii_digit())
}

/// Objects LaraNAS writes itself. Matched by their exact shape, so a user's own directory that is
/// merely called `versions` or `remote` is still indexed.
pub fn is_system_object(path: &str) -> bool {
    match path.split('/').collect::<Vec<_>>().as_slice() {
        ["chunks", _, _, hash] => hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
        ["versions", file, number] => is_number(file) && is_number(number),
        ["uploads", session, part] => is_number(session) && (is_number(part) || *part == "assembled"),
        ["remote", disk, "upload" | "read", _, ..] => is_number(disk),
        ["thumbnails", name] => name.strip_suffix(".png").is_some_and(is_number),
        _ => false,
    }
}

/// Directory path relative to the disk root, without leading or trailing `/`; "" = the root.
pub fn normalize_path(path: &str) -> Result<String, DiskIndexError> {
    let path = path.trim_matches('/');
    if path.is_empty() {
        return Ok(String::new());
    }
    let valid = path.split('/').all(|segment| {
        !segment.is_empty() && segment != "." && segment != ".." && !segment.contains(['\\', '\0', '\r', '\n'])
    });
    if valid {
        Ok(path.to_string())
    } else {
        Err(DiskIndexError::InvalidPath)
    }
}

fn contains(parent: &str, path: &str) -> bool {
    parent.is_empty()
        || path
            .strip_prefix(parent)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

async fn open(disk_id: u64) -> Result<(StorageDisk, DiskHandle), DiskIndexError> {
    let disk = StorageDisk::find(disk_id).await?.ok_or(DiskIndexError::DiskNotFound)?;
    if !disk.is_enabled {
        return Err(DiskIndexError::DiskDisabled);
    }
    let handle = file_disk::disk_for(Some(disk.id)).await?;
    Ok((disk, handle))
}

/// What an admin sees when picking a directory to index.
pub struct Browse {
    pub path: String,
    /// Full paths, sorted.
    pub directories: Vec<String>,
    /// Files directly in the directory that an index would look at.
    pub files: usize,
}

async fn list(handle: &DiskHandle, path: &str) -> Result<Browse, DiskIndexError> {
    let listing = handle
        .list_directory(path)
        .await
        .map_err(|err| DiskIndexError::Unreadable(err.to_string()))?;
    let mut directories = listing.directories;
    directories.retain(|dir| !is_ignored(file_name(dir)));
    directories.sort();
    Ok(Browse {
        path: path.to_string(),
        directories,
        files: listing
            .files
            .iter()
            .filter(|(file, _)| !is_ignored(file_name(file)) && !is_system_object(file))
            .count(),
    })
}

pub async fn browse(disk_id: u64, path: &str) -> Result<Browse, DiskIndexError> {
    let path = normalize_path(path)?;
    let (_, handle) = open(disk_id).await?;
    list(&handle, &path).await
}

pub struct StartInput<'a> {
    pub disk_id: u64,
    pub path: &'a str,
    pub user_id: u64,
    pub role: &'a str,
    /// Folder name; blank = the directory's name, or the disk's name for the whole disk.
    pub name: Option<&'a str>,
    pub reassign: bool,
}

/// The live folder of an earlier index of exactly `path`. Refuses a directory that an earlier index
/// already covers: its files are known, so the new folder would stay empty.
async fn earlier_folder(disk_id: u64, path: &str) -> Result<Option<Folder>, DiskIndexError> {
    let runs = DiskIndex::query()
        .filter(DiskIndex::disk_id.eq(disk_id) & DiskIndex::folder_id.is_not_null())
        .order_by(DiskIndex::id)
        .get()
        .await?;
    let mut same = None;
    for run in runs.iter().filter(|run| contains(&run.path, path)) {
        let Some(folder) = Folder::find_with_trashed(run.folder_id.unwrap_or_default()).await? else {
            continue;
        };
        if folder.is_trashed() {
            return Err(DiskIndexError::Trashed(folder.name));
        }
        if run.path != path {
            return Err(DiskIndexError::Covered(folder.name));
        }
        same = Some(folder);
    }
    Ok(same)
}

/// Create (or reuse) the folder, give the user their role on it and queue the job.
pub async fn start(input: StartInput<'_>, actor: &User) -> Result<DiskIndex, DiskIndexError> {
    if !ROLES.contains(&input.role) {
        return Err(DiskFolderError::InvalidRole.into());
    }
    let path = normalize_path(input.path)?;
    let user = User::find(input.user_id).await?.ok_or(DiskIndexError::UserNotFound)?;
    let (disk, handle) = open(input.disk_id).await?;
    let found = list(&handle, &path).await?;
    if found.directories.is_empty() && found.files == 0 {
        return Err(DiskIndexError::Empty);
    }

    let disk_id = disk.id;
    // The lock makes a second request wait here and then see the first one's run.
    let created = Box::pin(db::transaction(async |_tx| {
        db::query!("SELECT id FROM storage_disks WHERE id = {disk_id} FOR UPDATE")
            .select()
            .await?;
        Ok(create_run(&input, &disk, &user, &path).await)
    }))
    .await?;
    let index = created?;

    if let Some(folder_id) = index.folder_id {
        let props = json!({ "disk_id": disk_id, "path": path, "user_id": user.id });
        ActivityLogService::record_folder(actor, ACTION_DISK_INDEXED, folder_id, Some(props)).await;
    }
    // Boxed: with the sync queue the whole index runs inside this future.
    Box::pin(async { DiskIndexJob::dispatch(DiskIndexJob { index_id: index.id }).await }).await?;
    DiskIndex::find(index.id).await?.ok_or(DiskIndexError::NotFound)
}

/// Every refusal here comes before the first write, so committing after one changes nothing.
async fn create_run(
    input: &StartInput<'_>,
    disk: &StorageDisk,
    user: &User,
    path: &str,
) -> Result<DiskIndex, DiskIndexError> {
    let disk_id = disk.id;
    let active =
        db::query!("SELECT COUNT(*) FROM disk_indexes WHERE disk_id = {disk_id} AND status IN ('queued', 'running')")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
    if active > 0 {
        return Err(DiskIndexError::AlreadyActive);
    }
    let folder = match earlier_folder(disk_id, path).await? {
        Some(folder) => {
            disk_folders::replace_role(&folder, user, Some(input.role)).await?;
            folder
        }
        None => {
            let name = match input.name.map(str::trim).filter(|name| !name.is_empty()) {
                Some(name) => name,
                None if path.is_empty() => disk.name.as_str(),
                None => file_name(path),
            };
            let folder = disk_folders::create_root(disk_id, name, user, input.role).await?;
            Changes::record_folder(None, ChangeAction::Created, &folder, None).await?;
            folder
        }
    };
    Ok(create!(DiskIndex {
        disk_id: disk_id,
        path: path.to_string(),
        folder_id: Some(folder.id),
        user_id: user.id,
        reassign: input.reassign,
        status: STATUS_QUEUED.to_string(),
        total_files: 0,
        indexed_files: 0,
        known_files: 0,
        reassigned_files: 0,
        failed_files: 0,
        error: None,
        started_at: None,
        finished_at: None,
    })
    .await?)
}

/// Latest runs of a disk, newest first.
pub async fn runs(disk_id: u64) -> laravel::Result<Vec<DiskIndex>> {
    DiskIndex::query()
        .filter(DiskIndex::disk_id.eq(disk_id))
        .order_by(DiskIndex::id.desc())
        .limit(LIST_LIMIT)
        .get()
        .await
}

/// Stop a run. A running job notices before its next file; what it already indexed stays.
pub async fn cancel(index_id: u64) -> Result<DiskIndex, DiskIndexError> {
    let index = DiskIndex::find(index_id).await?.ok_or(DiskIndexError::NotFound)?;
    if !finish(index.id, STATUS_CANCELLED, None).await? {
        return Err(DiskIndexError::NotActive);
    }
    DiskIndex::find(index_id).await?.ok_or(DiskIndexError::NotFound)
}

pub async fn fail(index_id: u64, error: &str) -> laravel::Result<()> {
    finish(index_id, STATUS_FAILED, Some(error)).await.map(|_| ())
}

/// End an active run; `false` when it had already ended.
async fn finish(index_id: u64, status: &str, error: Option<&str>) -> laravel::Result<bool> {
    let now: Timestamp = laravel::now().into();
    let changed = db::query!(
        "UPDATE disk_indexes SET status = {status}, error = COALESCE({error}, error), finished_at = {now}, \
         updated_at = {now} WHERE id = {index_id} AND status IN ('queued', 'running')"
    )
    .update()
    .await?;
    Ok(changed > 0)
}

pub async fn run(index_id: u64) -> laravel::Result<()> {
    let now: Timestamp = laravel::now().into();
    let started = db::query!(
        "UPDATE disk_indexes SET status = {STATUS_RUNNING}, started_at = {now}, updated_at = {now} \
         WHERE id = {index_id} AND status = {STATUS_QUEUED}"
    )
    .update()
    .await?;
    if started == 0 {
        return Ok(());
    }
    let Some(index) = DiskIndex::find(index_id).await? else {
        return Ok(());
    };
    let disk_id = index.disk_id;
    let result = Indexer::open(index).await;
    let result = match result {
        Ok(mut indexer) => indexer.run().await,
        Err(err) => Err(err),
    };
    disk_usage::invalidate(disk_id);
    match result {
        Ok(()) => finish(index_id, STATUS_COMPLETED, None).await?,
        Err(err) => {
            tracing::warn!(index_id, error = %err, "disk index failed");
            finish(index_id, STATUS_FAILED, Some(&err.to_string())).await?
        }
    };
    Ok(())
}

/// A file row that already points at an object of the disk.
struct Known {
    file_id: u64,
    user_id: u64,
    folder_id: u64,
}

#[derive(Default)]
struct Counts {
    indexed: i64,
    known: i64,
    reassigned: i64,
    failed: i64,
    error: Option<String>,
}

struct Indexer {
    index: DiskIndex,
    disk: StorageDisk,
    handle: DiskHandle,
    root: Folder,
    /// Directory below `index.path` -> folder id; "" is `root`.
    folders: HashMap<String, u64>,
    counts: Counts,
}

impl Indexer {
    async fn open(index: DiskIndex) -> laravel::Result<Self> {
        let (disk, handle) = open(index.disk_id)
            .await
            .map_err(|err| laravel::Error::msg(err.to_string()))?;
        let root = match index.folder_id {
            Some(id) => Folder::find_alive(id).await?,
            None => None,
        }
        .ok_or_else(|| laravel::Error::msg("Thư mục đích đã bị xóa."))?;
        Ok(Self {
            folders: HashMap::from([(String::new(), root.id)]),
            index,
            disk,
            handle,
            root,
            counts: Counts::default(),
        })
    }

    async fn is_active(&self) -> laravel::Result<bool> {
        Ok(DiskIndex::find(self.index.id)
            .await?
            .is_some_and(|index| index.status == STATUS_RUNNING))
    }

    fn failed(&mut self, path: &str, err: &str) {
        tracing::warn!(index_id = self.index.id, path, error = err, "could not index");
        self.counts.failed += 1;
        self.counts.error.get_or_insert_with(|| format!("{path}: {err}"));
    }

    async fn save_progress(&self, total: usize) -> laravel::Result<()> {
        let now: Timestamp = laravel::now().into();
        db::table("disk_indexes")
            .filter(col("id").eq(self.index.id))
            .update(values! {
                total_files: i64::try_from(total).unwrap_or(i64::MAX),
                indexed_files: self.counts.indexed,
                known_files: self.counts.known,
                reassigned_files: self.counts.reassigned,
                failed_files: self.counts.failed,
                error: self.counts.error.clone(),
                updated_at: now,
            })
            .await?;
        Ok(())
    }

    async fn run(&mut self) -> laravel::Result<()> {
        let files = self.walk().await?;
        let known = self.known_files().await?;
        let own = self.own_objects().await?;
        let tree: HashSet<u64> = if self.index.reassign {
            QuotaService::tree_folder_ids(self.root.id).await?.into_iter().collect()
        } else {
            HashSet::new()
        };
        let files: Vec<_> = files.into_iter().filter(|(path, _)| !own.contains(path)).collect();
        let total = files.len();
        self.save_progress(total).await?;
        for (done, (path, size)) in files.into_iter().enumerate() {
            if !self.is_active().await? {
                break;
            }
            let result = match known.get(&path) {
                Some(file) if file.user_id != self.index.user_id && tree.contains(&file.folder_id) => {
                    self.reassign(file).await
                }
                Some(_) => {
                    self.counts.known += 1;
                    Ok(())
                }
                None => Box::pin(self.add(&path, size)).await,
            };
            if let Err(err) = result {
                self.failed(&path, &err.to_string());
            }
            if done % 50 == 49 {
                self.save_progress(total).await?;
            }
        }
        self.save_progress(total).await
    }

    /// Every file below `index.path`, one directory at a time, so that one unreadable directory does
    /// not stop the rest. Only the first one failing (wrong path, server gone) fails the run.
    async fn walk(&mut self) -> laravel::Result<Vec<(String, Option<u64>)>> {
        let mut files = Vec::new();
        let mut stack = vec![(self.index.path.clone(), 0_usize)];
        while let Some((directory, depth)) = stack.pop() {
            if !self.is_active().await? {
                return Ok(Vec::new());
            }
            let listing = match self.handle.list_directory(&directory).await {
                Ok(listing) => listing,
                Err(err) if depth == 0 => return Err(err),
                Err(err) => {
                    self.failed(&directory, &err.to_string());
                    continue;
                }
            };
            files.extend(
                listing
                    .files
                    .into_iter()
                    .filter(|(path, _)| !is_ignored(file_name(path)) && !is_system_object(path)),
            );
            for child in listing.directories {
                if is_ignored(file_name(&child)) {
                    continue;
                }
                if depth >= MAX_DEPTH {
                    self.failed(&child, "Thư mục lồng quá sâu.");
                    continue;
                }
                stack.push((child, depth + 1));
            }
        }
        files.sort();
        Ok(files)
    }

    /// Rows of this disk by path, trashed ones included: a file in the trash is not a new file.
    async fn known_files(&self) -> laravel::Result<HashMap<String, Known>> {
        let disk_id = self.disk.id;
        let default_flag = i64::from(self.disk.is_default);
        let rows = db::query!(
            "SELECT id, path, user_id, folder_id FROM files WHERE path IS NOT NULL AND type <> 'link' \
             AND (disk_id = {disk_id} OR ({default_flag} = 1 AND disk_id IS NULL))"
        )
        .select()
        .await?;
        rows.iter()
            .map(|row| {
                let known = Known {
                    file_id: row.try_get("id")?,
                    user_id: row.try_get("user_id")?,
                    folder_id: row.try_get("folder_id")?,
                };
                Ok((row.try_get::<String>("path")?, known))
            })
            .collect()
    }

    /// Objects that belong to LaraNAS but cannot be told by their path: thumbnails, old versions, and
    /// files deleted here whose delete has not reached the remote yet.
    async fn own_objects(&self) -> laravel::Result<HashSet<String>> {
        let disk_id = self.disk.id;
        let rows = db::query!(
            "SELECT data ->> 'original_path' AS path FROM media WHERE data ->> 'original_path' IS NOT NULL \
             UNION SELECT storage_path FROM file_versions WHERE storage_path IS NOT NULL \
             UNION SELECT path FROM remote_syncs WHERE disk_id = {disk_id}"
        )
        .select()
        .await?;
        rows.iter().map(|row| row.try_get::<String>("path")).collect()
    }

    async fn reassign(&mut self, file: &Known) -> laravel::Result<()> {
        let Some(row) = File::find(file.file_id).await? else {
            return Ok(());
        };
        QuotaService::change_owner(&row, self.index.user_id).await?;
        Changes::record_file(None, ChangeAction::Updated, row.id, row.folder_id, None).await?;
        self.counts.reassigned += 1;
        Ok(())
    }

    async fn add(&mut self, path: &str, size: Option<u64>) -> laravel::Result<()> {
        if path.chars().count() > MAX_COLUMN_LEN {
            return Err(laravel::Error::msg("Đường dẫn dài quá 255 ký tự."));
        }
        if path.chars().any(char::is_control) {
            return Err(laravel::Error::msg("Đường dẫn có ký tự điều khiển."));
        }
        let size = match size {
            Some(size) => size,
            None => self.handle.size(path).await?,
        };
        let size = i64::try_from(size).unwrap_or(i64::MAX);
        let below = path[self.index.path.len()..].trim_start_matches('/');
        let (directory, name) = below.rsplit_once('/').unwrap_or(("", below));
        let folder_id = self.folder_for(directory).await?;
        let name = free_name(folder_id, name).await?;
        let user_id = self.index.user_id;
        let disk_id = (!self.disk.is_default).then_some(self.disk.id);
        let file_type = file_type_for_name(&name).to_string();
        let file: File = db::transaction(async |_tx| {
            QuotaService::adjust_in(user_id, folder_id, size).await?;
            let file: File = create!(File {
                name: Some(name),
                path: Some(path.to_string()),
                file_type: file_type,
                size: size.to_string(),
                folder_id: folder_id,
                user_id: user_id,
                disk_id: disk_id,
            })
            .await?;
            Changes::record_file(None, ChangeAction::Created, file.id, folder_id, None).await?;
            Ok(file)
        })
        .await?;
        self.counts.indexed += 1;
        // Reading a remote disk's content would download all of it. Thumbnails are made when a page
        // first asks for them, on every disk.
        if !is_remote_driver(&self.disk.driver) {
            ContentIndexJob::queue_for(file.id).await;
        }
        Ok(())
    }

    /// Folder that mirrors `directory`, created with its missing parents. New folders take the members
    /// of the folder above.
    async fn folder_for(&mut self, directory: &str) -> laravel::Result<u64> {
        if let Some(id) = self.folders.get(directory) {
            return Ok(*id);
        }
        let mut parent = self.root.clone();
        let mut below = String::new();
        for name in directory.split('/') {
            if !below.is_empty() {
                below.push('/');
            }
            below.push_str(name);
            if let Some(id) = self.folders.get(&below) {
                parent = Folder::find_alive(*id)
                    .await?
                    .ok_or_else(|| laravel::Error::msg("Thư mục cha đã bị xóa."))?;
                continue;
            }
            let existing = Folder::query()
                .filter(Folder::deleted_at.is_null() & Folder::name.eq(name) & Folder::folder_id.eq(parent.id))
                .first()
                .await?;
            parent = match existing {
                Some(folder) => folder,
                None => create_folder(&parent, name).await?,
            };
            self.folders.insert(below.clone(), parent.id);
        }
        Ok(parent.id)
    }
}

async fn create_folder(parent: &Folder, name: &str) -> laravel::Result<Folder> {
    let name = name.to_string();
    Box::pin(db::transaction(async |_tx| {
        let folder: Folder = create!(Folder {
            name: name,
            folder_id: parent.id,
            permission: parent.permission.clone(),
        })
        .await?;
        folder.init_authored_folder().await?;
        folder.assign_role_after_create(parent).await?;
        Changes::record_folder(None, ChangeAction::Created, &folder, None).await?;
        Ok(folder)
    }))
    .await
}

/// `(name, folder_id)` is unique in `files`, trashed rows included: add ` (1)`, ` (2)`… when taken.
async fn free_name(folder_id: u64, name: &str) -> laravel::Result<String> {
    let (base, extension) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    let mut candidate = name.to_string();
    let mut counter = 1;
    while File::query()
        .filter(File::folder_id.eq(folder_id) & File::name.eq(candidate.clone()))
        .count()
        .await?
        > 0
    {
        candidate = format!("{base} ({counter}){extension}");
        counter += 1;
    }
    Ok(candidate)
}
