use laravel::config::Section;

/// Gioi han cua disk `remote_cache` (duong dan: `REMOTE_CACHE_PATH`, xem `filesystems.rs`).
#[derive(Debug, Clone, Section)]
pub struct RemoteCacheConfig {
    /// MiB; `0` = khong gioi han.
    #[env("REMOTE_CACHE_QUOTA_MB", default = 0)]
    pub quota_mb: u64,
}

impl RemoteCacheConfig {
    pub fn quota_bytes(&self) -> Option<u64> {
        (self.quota_mb > 0).then(|| self.quota_mb.saturating_mul(1024 * 1024))
    }
}
