use laravel::config::Section;

/// Drive ma Manager tu tao (docs/ke-hoach-quan-ly-tao-nhom.md).
#[derive(Debug, Clone, Section)]
pub struct TeamConfig {
    /// So drive toi da moi Manager tu tao; `0` tat tinh nang.
    #[env("MANAGER_MAX_DRIVES", default = 3)]
    pub manager_max_drives: i64,
    /// Han muc cua drive do Manager tao, tinh bang GiB.
    #[env("MANAGER_DRIVE_QUOTA_GB", default = 15)]
    pub manager_drive_quota_gb: i64,
}

impl TeamConfig {
    pub fn current() -> Self {
        laravel::config().section::<Self>().clone()
    }

    pub fn manager_drive_quota_bytes(&self) -> i64 {
        self.manager_drive_quota_gb.max(0).saturating_mul(1 << 30)
    }
}
