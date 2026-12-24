//! Remote disks (SFTP, WebDAV and FTP) proxied through a local cache disk.
//!
//! - Writes land in the cache disk's `remote/<id>/upload/` area and a `remote_syncs` row; the
//!   request returns at once and `RemoteSyncJob` pushes the bytes later. An `upload` row keeps its
//!   cache file from eviction until the remote has it, so a dead remote never loses an upload.
//! - Reads serve the pending upload, else the read cache (`remote/<id>/read/`), else download the
//!   file from the remote into the read cache first. The read cache is evicted oldest-first when the
//!   cache disk goes over its quota.
//! - Deletes drop both cache copies and queue a `delete` row for the remote.
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, SystemTime};

use laravel::db;
use laravel::storage::{self, Bytes, Disk, EntryStream, ReadFile};
use laravel::stream::{Stream, TryStreamExt};
use laravel::time::{Timestamp, ToSpan};
use opendal::{ErrorKind, Operator};

use crate::config::{REMOTE_CACHE_DISK, RemoteCacheConfig};
use crate::models::StorageDisk;
use crate::services::disk_registry::{
    DiskConfig, DiskError, ROLE_CACHE, SftpDiskConfig, decrypt_secret, framework_disk, is_remote_driver,
};
use crate::services::disk_usage;
use crate::services::storage::StorageError;
use crate::services::{ftp_disk, webdav_disk};

pub const STATUS_UPLOAD: &str = "upload";
pub const STATUS_DELETE: &str = "delete";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const SYNC_BATCH: i64 = 200;
const MAX_BACKOFF_MINUTES: i64 = 60;

/// A remote file that does not exist. The name ends in `NotFound`, which `file_disk` and `storage`
/// treat as "already gone".
#[derive(Debug, thiserror::Error)]
#[error("Không tìm thấy tệp trên ổ từ xa: {0}")]
pub struct RemoteNotFound(String);

/// A name with a line break or another control character, on an FTP disk.
#[derive(Debug, thiserror::Error)]
#[error("Tên tệp có ký tự xuống dòng hoặc ký tự điều khiển, không lưu được lên ổ FTP.")]
pub struct UnsafeName;

fn not_found(path: &str) -> laravel::Error {
    laravel::Error::new(404, RemoteNotFound(path.to_string()))
}

fn remote_error(path: &str, err: opendal::Error) -> laravel::Error {
    if err.kind() == ErrorKind::NotFound {
        not_found(path)
    } else {
        laravel::Error::msg(format!("Ổ từ xa lỗi ({path}): {err}"))
    }
}

/// One directory of a disk: full paths relative to the disk root, without a trailing `/`.
#[derive(Debug, Default)]
pub struct Listing {
    pub directories: Vec<String>,
    /// Path and size; the size is `None` when the disk does not list it (see `DiskHandle::size`).
    pub files: Vec<(String, Option<u64>)>,
}

/// A disk to read and write through: a framework disk (local, S3) or a remote disk behind the cache.
#[derive(Clone)]
pub enum DiskHandle {
    Framework(Disk),
    Remote(Arc<RemoteDisk>),
}

impl DiskHandle {
    pub async fn exists(&self, path: &str) -> laravel::Result<bool> {
        match self {
            Self::Framework(disk) => disk.exists(path).await,
            Self::Remote(remote) => remote.exists(path).await,
        }
    }

    pub async fn get_with_limit(&self, path: &str, limit: u64) -> laravel::Result<Bytes> {
        match self {
            Self::Framework(disk) => disk.get_with_limit(path, limit).await,
            Self::Remote(remote) => {
                let local = remote.local_copy(path).await?;
                remote.cache.disk.get_with_limit(&local, limit).await
            }
        }
    }

    pub async fn read_stream(&self, path: &str) -> laravel::Result<ReadFile> {
        match self {
            Self::Framework(disk) => disk.read_stream(path).await,
            Self::Remote(remote) => {
                let local = remote.local_copy(path).await?;
                remote.cache.disk.read_stream(&local).await
            }
        }
    }

    pub async fn mime_type(&self, path: &str) -> laravel::Result<Option<String>> {
        match self {
            Self::Framework(disk) => disk.mime_type(path).await,
            Self::Remote(remote) => {
                let local = remote.local_copy(path).await?;
                remote.cache.disk.mime_type(&local).await
            }
        }
    }

    pub async fn last_modified(&self, path: &str) -> laravel::Result<Option<SystemTime>> {
        match self {
            Self::Framework(disk) => disk.last_modified(path).await,
            Self::Remote(remote) => remote.last_modified(path).await,
        }
    }

    pub async fn put(&self, path: &str, bytes: Bytes) -> laravel::Result<()> {
        match self {
            Self::Framework(disk) => disk.put(path, bytes).await,
            Self::Remote(remote) => remote.put(path, bytes).await,
        }
    }

    pub async fn write_stream<S, E>(&self, path: &str, stream: S) -> laravel::Result<()>
    where
        S: Stream<Item = Result<Bytes, E>> + Send + 'static,
        E: Into<laravel::Error> + 'static,
    {
        match self {
            Self::Framework(disk) => disk.write_stream(path, stream).await,
            Self::Remote(remote) => {
                let cache_path = remote.upload_path(path);
                remote.cache.disk.write_stream(&cache_path, stream).await?;
                let size = remote.cache.disk.size(&cache_path).await?;
                remote.record(path, STATUS_UPLOAD, Some(cache_path), size).await
            }
        }
    }

    pub async fn delete(&self, path: &str) -> laravel::Result<()> {
        match self {
            Self::Framework(disk) => disk.delete(path).await,
            Self::Remote(remote) => remote.delete(path).await,
        }
    }

    /// ponytail: a remote disk reports no directories, so chunk reconcile skips it. Add a remote
    /// listing here when remote disks start holding chunks that need reconciling.
    pub async fn directory_exists(&self, path: &str) -> laravel::Result<bool> {
        match self {
            Self::Framework(disk) => disk.directory_exists(path).await,
            Self::Remote(_) => Ok(false),
        }
    }

    pub async fn size(&self, path: &str) -> laravel::Result<u64> {
        match self {
            Self::Framework(disk) => disk.size(path).await,
            Self::Remote(remote) => remote.size(path).await,
        }
    }

    /// What is directly in the directory `path` ("" = the root). A remote disk is asked directly, so
    /// writes still waiting in the cache are not listed.
    pub async fn list_directory(&self, path: &str) -> laravel::Result<Listing> {
        match self {
            Self::Framework(disk) => Ok(Listing {
                directories: disk.directories(path).try_collect().await?,
                files: disk.files(path).map_ok(|file| (file, None)).try_collect().await?,
            }),
            Self::Remote(remote) => remote.list_directory(path).await,
        }
    }

    pub fn all_files(&self, path: &str) -> EntryStream {
        match self {
            Self::Framework(disk) => disk.all_files(path),
            Self::Remote(remote) => {
                let remote = Arc::clone(remote);
                let prefix = path.to_string();
                Box::pin(
                    laravel::stream::once(async move { remote.list_files(&prefix).await })
                        .map_ok(|paths| laravel::stream::iter(paths.into_iter().map(Ok::<String, laravel::Error>)))
                        .try_flatten(),
                )
            }
        }
    }
}

/// The local disk that fronts remote disks: the first enabled disk with `role = cache`, else the
/// `remote_cache` disk of the config (`REMOTE_CACHE_PATH`). Never `FILESYSTEM_DISK`.
pub struct CacheDisk {
    pub disk: Disk,
    pub quota_bytes: Option<u64>,
    /// The `role = cache` disk; `None` for the `remote_cache` disk of the config.
    row: Option<StorageDisk>,
}

impl CacheDisk {
    async fn free_space(&self) -> laravel::Result<Option<u64>> {
        match &self.row {
            Some(row) => Ok(disk_usage::usage(row).await?.free),
            None => match self.disk.path("")? {
                Some(path) => disk_usage::free_space(path).await,
                None => Ok(None),
            },
        }
    }
}

pub async fn cache_disk() -> Result<CacheDisk, StorageError> {
    let row = StorageDisk::query()
        .filter(StorageDisk::role.eq(ROLE_CACHE.to_string()) & StorageDisk::is_enabled.eq(true))
        .order_by(StorageDisk::id)
        .first()
        .await?;
    let Some(row) = row else {
        return Ok(CacheDisk {
            disk: storage::disk(REMOTE_CACHE_DISK)?,
            quota_bytes: laravel::config().section::<RemoteCacheConfig>().quota_bytes(),
            row: None,
        });
    };
    if row.health_status == "offline" {
        return Err(StorageError::CacheOffline);
    }
    Ok(CacheDisk {
        disk: framework_disk(&row)?,
        quota_bytes: row.quota_bytes.and_then(|quota| u64::try_from(quota).ok()),
        row: Some(row),
    })
}

/// 507 when the upload area of the cache cannot take `size` more bytes. Pending uploads count against
/// the cache disk's quota and its free partition space; the read cache never blocks a write.
pub async fn ensure_upload_room(size: u64) -> Result<(), StorageError> {
    let cache = cache_disk().await?;
    let pending = pending_upload_bytes().await?;
    if let Some(quota) = cache.quota_bytes
        && pending.saturating_add(size) > quota
    {
        return Err(StorageError::InsufficientSpace {
            free: quota.saturating_sub(pending),
        });
    }
    if let Some(free) = cache.free_space().await?
        && size > free
    {
        return Err(StorageError::InsufficientSpace { free });
    }
    Ok(())
}

async fn pending_upload_bytes() -> laravel::Result<u64> {
    let status = STATUS_UPLOAD;
    let total = db::query!("SELECT COALESCE(SUM(size), 0) FROM remote_syncs WHERE status = {status}")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    Ok(u64::try_from(total).unwrap_or(0))
}

/// In-memory stand-ins for remote disks, per application (registered in `app.rs`). Living in the
/// container keeps parallel tests apart: their disk ids can repeat across test databases.
#[derive(Default)]
pub struct RemoteFakes(RwLock<HashMap<u64, Operator>>);

/// Tests: serve remote disk `disk_id` from memory instead of a real server. Returns the operator so a
/// test can look at what reached the "remote".
pub async fn fake(disk_id: u64) -> laravel::Result<Operator> {
    let operator = Operator::new(opendal::services::Memory::default())
        .map_err(|err| laravel::Error::msg(format!("cannot build in-memory operator: {err}")))?;
    let fakes = laravel::resolve::<RemoteFakes>().await?;
    fakes
        .0
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(disk_id, operator.clone());
    Ok(operator)
}

async fn faked(disk_id: u64) -> Option<Operator> {
    let fakes = laravel::resolve::<RemoteFakes>().await.ok()?;
    fakes
        .0
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&disk_id)
        .cloned()
}

/// OpenDAL operator for an SFTP config. A key path wins over a password when both are set.
pub fn sftp_operator(config: &SftpDiskConfig) -> Result<Operator, DiskError> {
    let mut builder = opendal::services::Sftp::default()
        .endpoint(&format!("ssh://{}:{}", config.host.trim(), config.port))
        .user(config.username.trim())
        .known_hosts_strategy(&config.known_hosts)
        .connect_timeout(CONNECT_TIMEOUT);
    let root = config.root.trim();
    if !root.is_empty() {
        builder = builder.root(root);
    }
    match (&config.key_path, &config.password_encrypted) {
        (Some(key), _) if !key.trim().is_empty() => builder = builder.key(key.trim()),
        (_, Some(secret)) => builder = builder.password(&decrypt_secret(secret)?),
        _ => {}
    }
    Operator::new(builder).map_err(|err| DiskError::InvalidConfig(format!("Cấu hình SFTP không hợp lệ: {err}")))
}

pub fn operator(config: &DiskConfig) -> Result<Operator, DiskError> {
    match config {
        DiskConfig::Sftp(config) => sftp_operator(config),
        DiskConfig::Webdav(config) => webdav_disk::operator(config),
        DiskConfig::Ftp(config) => ftp_disk::operator(config),
        DiskConfig::Local(_) | DiskConfig::S3(_) => {
            Err(DiskError::InvalidConfig("Ổ đĩa không phải ổ từ xa.".to_string()))
        }
    }
}

/// The operator of a remote disk and its config (`None` for an in-memory fake).
async fn connect(disk: &StorageDisk) -> Result<(Operator, Option<DiskConfig>), DiskError> {
    if let Some(operator) = faked(disk.id).await {
        return Ok((operator, None));
    }
    let config = DiskConfig::from_json(&disk.driver, &disk.config)?;
    let operator = operator(&config)?;
    Ok((operator, Some(config)))
}

fn probe_error(action: &str, err: &opendal::Error) -> String {
    // SFTP reports a host key it does not trust as `PermissionDenied`: that is not a wrong password.
    if err.message().starts_with("host key verification failed") {
        return format!(
            "{action}: không xác minh được khóa của máy chủ SFTP ({}). Nếu máy chủ vừa đổi khóa, hãy sửa dòng của \
             nó trong known_hosts; nếu không, có thể máy khác đang giả làm máy chủ này.",
            err.message()
        );
    }
    if err.message() == "failed to load SSH private key" {
        return format!(
            "{action}: không đọc được tệp khóa SSH trên máy chủ LaraNAS, hãy kiểm tra đường dẫn, quyền đọc và \
             bảo đảm khóa không có passphrase."
        );
    }
    if err.kind() == ErrorKind::PermissionDenied {
        return format!("{action}: máy chủ từ chối, hãy kiểm tra tài khoản, mật khẩu (hoặc khóa SSH) và quyền ghi.");
    }
    if err.kind() == ErrorKind::NotFound {
        return format!(
            "{action}: máy chủ báo không có thư mục hoặc tài khoản không có quyền ghi, hãy kiểm tra đường dẫn ({err})."
        );
    }
    // Synology answers this for every path outside a shared folder.
    if err.to_string().contains("service: webdav") && err.to_string().contains("status: 405") {
        return format!(
            "{action}: máy chủ không cho dùng WebDAV ở đường dẫn này (HTTP 405). Hãy điền đường dẫn bắt đầu bằng tên \
             một thư mục chia sẻ mà tài khoản được ghi, ví dụ /ten-thu-muc-chia-se/laranas."
        );
    }
    if err.message() == "ftp error" && err.to_string().contains("certificate") {
        return format!("{action}: chứng chỉ TLS của máy chủ FTP không được tin cậy hoặc không khớp tên máy ({err}).");
    }
    format!("{action}: {err}")
}

/// Write, read back and delete a probe object directly on the remote (no cache).
pub async fn probe_operator(operator: &Operator, config: Option<&DiskConfig>) -> Result<(), String> {
    let key = format!(".laranas-probe/{}", uuid::Uuid::new_v4());
    let payload = "laranas-probe";
    ensure_parent(operator, &key).await;
    if let Err(err) = operator.write(&key, payload).await {
        if let Some(DiskConfig::Webdav(config)) = config
            && err.message() == "send http request"
            && let Some(problem) = webdav_disk::certificate_problem(config).await
        {
            return Err(problem);
        }
        return Err(probe_error("Không ghi được tệp thử", &err));
    }
    let read = operator
        .read(&key)
        .await
        .map_err(|err| probe_error("Không đọc lại được tệp thử", &err));
    let removed = operator
        .delete(&key)
        .await
        .map_err(|err| probe_error("Không xóa được tệp thử", &err));
    if read?.to_bytes().as_ref() != payload.as_bytes() {
        return Err("Nội dung tệp thử đọc lại không khớp.".to_string());
    }
    removed
}

/// Health probe of a remote disk, straight against the server.
pub async fn probe(disk: &StorageDisk) -> Result<(), String> {
    let (operator, config) = connect(disk).await.map_err(|err| err.to_string())?;
    probe_operator(&operator, config.as_ref()).await
}

/// SFTP has no "create parents on write"; make the parent directory first and ignore "exists".
async fn ensure_parent(operator: &Operator, path: &str) {
    if let Some((parent, _)) = path.rsplit_once('/')
        && !parent.is_empty()
        && let Err(err) = operator.create_dir(&format!("{parent}/")).await
        && err.kind() != ErrorKind::AlreadyExists
    {
        tracing::debug!(%err, path, "remote parent directory not created");
    }
}

pub struct RemoteDisk {
    disk_id: u64,
    operator: Operator,
    config: Option<DiskConfig>,
    cache: CacheDisk,
}

struct Pending {
    id: u64,
    status: String,
    cache_path: Option<String>,
    revision: i64,
    attempts: i64,
    path: String,
}

impl Pending {
    fn from_row(row: &laravel::db::Row) -> laravel::Result<Self> {
        Ok(Self {
            id: row.try_get("id")?,
            status: row.try_get("status")?,
            cache_path: row.try_get("cache_path")?,
            revision: row.try_get("revision")?,
            attempts: row.try_get("attempts")?,
            path: row.try_get("path")?,
        })
    }
}

/// Open a remote disk with its cache. Fails with `CacheOffline` when its cache disk is offline.
pub async fn open(disk: &StorageDisk) -> Result<RemoteDisk, StorageError> {
    if !is_remote_driver(&disk.driver) {
        return Err(StorageError::Other(laravel::Error::msg("not a remote disk")));
    }
    let (operator, config) = connect(disk)
        .await
        .map_err(|err| StorageError::Other(laravel::Error::msg(err.to_string())))?;
    Ok(RemoteDisk {
        disk_id: disk.id,
        operator,
        config,
        cache: cache_disk().await?,
    })
}

impl RemoteDisk {
    /// A fresh cache file per write, so a sync in flight never sees its file replaced underneath it.
    fn upload_path(&self, path: &str) -> String {
        let name = path.rsplit('/').next().unwrap_or(path);
        format!("remote/{}/upload/{}-{name}", self.disk_id, uuid::Uuid::new_v4())
    }

    fn read_path(&self, path: &str) -> String {
        format!("remote/{}/read/{path}", self.disk_id)
    }

    fn is_ftp(&self) -> bool {
        matches!(self.config, Some(DiskConfig::Ftp(_)))
    }

    /// Row waiting for `path`. Every access by path starts here, so a path that FTP cannot carry safely
    /// is refused here too.
    async fn pending(&self, path: &str) -> laravel::Result<Option<Pending>> {
        if self.is_ftp() && !ftp_disk::is_safe(path) {
            return Err(laravel::Error::new(422, UnsafeName));
        }
        let disk_id = self.disk_id;
        let row = db::query!(
            "SELECT id, path, status, cache_path, revision, attempts FROM remote_syncs \
             WHERE disk_id = {disk_id} AND path = {path}"
        )
        .select_one()
        .await?;
        row.as_ref().map(Pending::from_row).transpose()
    }

    async fn exists(&self, path: &str) -> laravel::Result<bool> {
        match self.pending(path).await? {
            Some(pending) => return Ok(pending.status == STATUS_UPLOAD),
            None if self.cache.disk.exists(&self.read_path(path)).await? => return Ok(true),
            None => {}
        }
        self.operator.exists(path).await.map_err(|err| remote_error(path, err))
    }

    /// Path on the cache disk holding the current bytes of `path`, downloading it when needed.
    async fn local_copy(&self, path: &str) -> laravel::Result<String> {
        match self.pending(path).await? {
            Some(pending) if pending.status == STATUS_UPLOAD => {
                return pending.cache_path.ok_or_else(|| not_found(path));
            }
            Some(_) => return Err(not_found(path)),
            None => {}
        }
        let read = self.read_path(path);
        if self.cache.disk.exists(&read).await? {
            return Ok(read);
        }
        self.operator.stat(path).await.map_err(|err| remote_error(path, err))?;
        let reader = self
            .operator
            .reader(path)
            .await
            .map_err(|err| remote_error(path, err))?;
        let stream = reader
            .into_bytes_stream(..)
            .await
            .map_err(|err| remote_error(path, err))?
            .map_err(|err| laravel::Error::msg(format!("Ổ từ xa lỗi khi đọc: {err}")));
        self.cache.disk.write_stream(&read, stream).await?;
        if let Err(err) = evict_read_cache(&self.cache).await {
            tracing::warn!(%err, "remote read cache eviction failed");
        }
        Ok(read)
    }

    async fn last_modified(&self, path: &str) -> laravel::Result<Option<SystemTime>> {
        match self.pending(path).await? {
            Some(pending) if pending.status == STATUS_UPLOAD => match pending.cache_path {
                Some(cache_path) => self.cache.disk.last_modified(&cache_path).await,
                None => Ok(None),
            },
            Some(_) => Err(not_found(path)),
            None => {
                let meta = self.operator.stat(path).await.map_err(|err| remote_error(path, err))?;
                Ok(meta.last_modified().map(SystemTime::from))
            }
        }
    }

    async fn put(&self, path: &str, bytes: Bytes) -> laravel::Result<()> {
        let cache_path = self.upload_path(path);
        let size = bytes.len() as u64;
        self.cache.disk.put(&cache_path, bytes).await?;
        self.record(path, STATUS_UPLOAD, Some(cache_path), size).await
    }

    async fn delete(&self, path: &str) -> laravel::Result<()> {
        let read = self.read_path(path);
        if self.cache.disk.exists(&read).await? {
            self.cache.disk.delete(&read).await?;
        }
        self.record(path, STATUS_DELETE, None, 0).await
    }

    /// Queue `status` for `path` (one row per path, newest write wins) and wake the sync job.
    async fn record(&self, path: &str, status: &str, cache_path: Option<String>, size: u64) -> laravel::Result<()> {
        let previous = self.pending(path).await?.and_then(|pending| pending.cache_path);
        let disk_id = self.disk_id;
        let size = i64::try_from(size).unwrap_or(i64::MAX);
        let now: Timestamp = laravel::now().into();
        db::query!(
            "INSERT INTO remote_syncs \
             (disk_id, path, status, cache_path, size, revision, attempts, last_error, next_attempt_at, created_at, updated_at) \
             VALUES ({disk_id}, {path}, {status}, {cache_path}, {size}, 1, 0, NULL, {now}, {now}, {now}) \
             ON CONFLICT (disk_id, path) DO UPDATE SET status = excluded.status, cache_path = excluded.cache_path, \
             size = excluded.size, revision = remote_syncs.revision + 1, attempts = 0, last_error = NULL, \
             next_attempt_at = excluded.next_attempt_at, updated_at = excluded.updated_at"
        )
        .update()
        .await?;
        if let Some(previous) = previous
            && self.cache.disk.exists(&previous).await?
        {
            self.cache.disk.delete(&previous).await?;
        }
        // Boxed: with the sync queue the whole sync runs inside this future (as `ThumbnailJob` does).
        Box::pin(crate::jobs::RemoteSyncJob::queue()).await;
        Ok(())
    }

    async fn size(&self, path: &str) -> laravel::Result<u64> {
        let meta = self.operator.stat(path).await.map_err(|err| remote_error(path, err))?;
        Ok(meta.content_length())
    }

    async fn list_directory(&self, path: &str) -> laravel::Result<Listing> {
        if self.is_ftp() && !ftp_disk::is_safe(path) {
            return Err(laravel::Error::new(422, UnsafeName));
        }
        let directory = if path.is_empty() {
            "/".to_string()
        } else {
            format!("{path}/")
        };
        let entries = self
            .operator
            .list(&directory)
            .await
            .map_err(|err| remote_error(path, err))?;
        let mut listing = Listing::default();
        for entry in entries {
            let name = entry.path().trim_matches('/');
            // Most servers list the directory itself too.
            if name.is_empty() || name == path {
                continue;
            }
            if entry.metadata().is_dir() {
                listing.directories.push(name.to_string());
            } else if entry.metadata().is_file() {
                listing
                    .files
                    .push((name.to_string(), Some(entry.metadata().content_length())));
            }
        }
        Ok(listing)
    }

    /// Remote files under `prefix`, plus uploads still waiting, minus deletes still waiting.
    async fn list_files(&self, prefix: &str) -> laravel::Result<Vec<String>> {
        let mut paths = BTreeSet::new();
        match self.operator.list_with(&format!("{prefix}/")).recursive(true).await {
            Ok(entries) => paths.extend(
                entries
                    .into_iter()
                    .filter(|entry| entry.metadata().is_file())
                    .map(|entry| entry.path().to_string()),
            ),
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => return Err(remote_error(prefix, err)),
        }
        let disk_id = self.disk_id;
        let like = format!("{prefix}/%");
        for row in db::query!("SELECT id, path, status, cache_path, revision, attempts FROM remote_syncs WHERE disk_id = {disk_id} AND path LIKE {like}")
            .select()
            .await?
        {
            let pending = Pending::from_row(&row)?;
            if pending.status == STATUS_UPLOAD {
                paths.insert(pending.path);
            } else {
                paths.remove(&pending.path);
            }
        }
        Ok(paths.into_iter().collect())
    }

    async fn push(&self, pending: &Pending) -> laravel::Result<()> {
        if pending.status == STATUS_DELETE {
            return match self.operator.delete(&pending.path).await {
                Ok(()) => Ok(()),
                Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
                Err(err) => Err(remote_error(&pending.path, err)),
            };
        }
        let cache_path = pending.cache_path.as_deref().ok_or_else(|| not_found(&pending.path))?;
        ensure_parent(&self.operator, &pending.path).await;
        if let Some(DiskConfig::Webdav(webdav)) = &self.config {
            let file = self
                .cache
                .disk
                .path(cache_path)?
                .ok_or_else(|| laravel::Error::msg("Ổ cache của ổ WebDAV phải là ổ local."))?;
            let size = self.cache.disk.size(cache_path).await?;
            return webdav_disk::put_file(webdav, &pending.path, &file, size).await;
        }
        let mut file = self.cache.disk.read_stream(cache_path).await?;
        let mut writer = self
            .operator
            .writer(&pending.path)
            .await
            .map_err(|err| remote_error(&pending.path, err))?;
        while let Some(chunk) = file.stream.try_next().await? {
            writer
                .write(chunk)
                .await
                .map_err(|err| remote_error(&pending.path, err))?;
        }
        let closed = if self.is_ftp() {
            ftp_disk::close(&self.operator, &mut writer, &pending.path).await
        } else {
            writer.close().await.map(drop)
        };
        closed.map_err(|err| remote_error(&pending.path, err))
    }

    /// The row is done only if no newer write replaced it meanwhile (`revision` still matches).
    async fn settle(&self, pending: &Pending) -> laravel::Result<()> {
        let (id, revision) = (pending.id, pending.revision);
        let done = db::query!("DELETE FROM remote_syncs WHERE id = {id} AND revision = {revision}")
            .update()
            .await?;
        if done == 0 || pending.status != STATUS_UPLOAD {
            return Ok(());
        }
        let Some(cache_path) = pending.cache_path.as_deref() else {
            return Ok(());
        };
        let read = self.read_path(&pending.path);
        if self.cache.disk.exists(&read).await? {
            self.cache.disk.delete(&read).await?;
        }
        self.cache.disk.move_to(cache_path, &read).await?;
        if let Err(err) = evict_read_cache(&self.cache).await {
            tracing::warn!(%err, "remote read cache eviction failed");
        }
        Ok(())
    }
}

/// Drop the oldest read-cache files until the cache disk is back under its quota. Upload
/// files are never dropped: they are the only copy until the remote has them.
/// ponytail: lists the whole cache on each call; keep an index table if the cache grows to many files.
async fn evict_read_cache(cache: &CacheDisk) -> laravel::Result<()> {
    let Some(quota) = cache.quota_bytes else {
        return Ok(());
    };
    let mut total = pending_upload_bytes().await?;
    let mut entries = Vec::new();
    let mut listing = cache.disk.all_files("remote");
    while let Some(path) = listing.try_next().await? {
        if path.contains("/read/") {
            let meta = cache.disk.metadata(&path).await?;
            total = total.saturating_add(meta.size);
            entries.push((meta.last_modified, meta.size, path));
        }
    }
    entries.sort_by_key(|(modified, _, _)| *modified);
    for (_, size, path) in entries {
        if total <= quota {
            break;
        }
        cache.disk.delete(&path).await?;
        total = total.saturating_sub(size);
    }
    Ok(())
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SyncReport {
    pub pushed: u64,
    pub deleted: u64,
    pub failed: u64,
}

/// Push every due `remote_syncs` row. A row that fails waits longer each time (1, 2, 4… up to 60
/// minutes) and keeps its cache file.
pub async fn sync_due() -> laravel::Result<SyncReport> {
    let now: Timestamp = laravel::now().into();
    let limit = SYNC_BATCH;
    let rows = db::query!(
        "SELECT id, disk_id, path, status, cache_path, revision, attempts FROM remote_syncs \
         WHERE next_attempt_at IS NULL OR next_attempt_at <= {now} ORDER BY id LIMIT {limit}"
    )
    .select()
    .await?;
    let mut by_disk: HashMap<u64, Vec<Pending>> = HashMap::new();
    for row in &rows {
        by_disk
            .entry(row.try_get::<u64>("disk_id")?)
            .or_default()
            .push(Pending::from_row(row)?);
    }
    let mut report = SyncReport::default();
    for (disk_id, items) in by_disk {
        let remote = match StorageDisk::find(disk_id).await? {
            Some(disk) => open(&disk).await.map_err(|err| err.to_string()),
            None => Err("Ổ đĩa không còn tồn tại.".to_string()),
        };
        for pending in &items {
            let result = match &remote {
                Ok(remote) => match remote.push(pending).await {
                    Ok(()) => remote.settle(pending).await.map_err(|err| err.to_string()),
                    Err(err) => Err(err.to_string()),
                },
                Err(err) => Err(err.clone()),
            };
            match result {
                Ok(()) if pending.status == STATUS_DELETE => report.deleted += 1,
                Ok(()) => report.pushed += 1,
                Err(err) => {
                    report.failed += 1;
                    tracing::warn!(disk_id, path = %pending.path, error = %err, "remote sync failed");
                    retry_later(pending, &err, now).await?;
                }
            }
        }
    }
    Ok(report)
}

async fn retry_later(pending: &Pending, error: &str, now: Timestamp) -> laravel::Result<()> {
    let attempts = pending.attempts + 1;
    let minutes = 1_i64
        .checked_shl(u32::try_from(attempts - 1).unwrap_or(31).min(30))
        .unwrap_or(MAX_BACKOFF_MINUTES)
        .min(MAX_BACKOFF_MINUTES);
    let next = now
        .checked_add(minutes.minutes())
        .map_err(|err| laravel::Error::msg(format!("cannot compute next sync attempt: {err}")))?;
    let (id, revision) = (pending.id, pending.revision);
    let error = error.to_string();
    db::query!(
        "UPDATE remote_syncs SET attempts = {attempts}, last_error = {error}, next_attempt_at = {next}, updated_at = {now} \
         WHERE id = {id} AND revision = {revision}"
    )
    .update()
    .await?;
    Ok(())
}
