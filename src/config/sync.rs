use laravel::config::Section;

/// Bao tri chunk store va nhat ky `changes` (docs/ke-hoach-delta-sync.md, P6).
#[derive(Debug, Clone, Section)]
pub struct SyncConfig {
    /// Blob mo coi (`ref_count = 0`) duoc giu them bay nhieu gio truoc khi GC
    /// xoa, de upload dang chay kip `retain`.
    #[env("CHUNK_GC_GRACE_HOURS", default = 24)]
    pub gc_grace_hours: i64,
    /// Chunk chi thuoc phien ban cu, khong doc trong bay nhieu ngay, chuyen
    /// sang disk `cold`.
    #[env("CHUNK_COLD_AFTER_DAYS", default = 60)]
    pub cold_after_days: i64,
    /// Dong `changes` cu hon bay nhieu ngay bi xoa; client co cursor cu hon
    /// nhan 410 va dong bo lai tu dau.
    #[env("CHANGES_RETENTION_DAYS", default = 30)]
    pub changes_retention_days: i64,
}

impl SyncConfig {
    pub fn current() -> Self {
        laravel::config().section::<Self>().clone()
    }
}
