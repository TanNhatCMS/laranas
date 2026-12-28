use laravel::config::Section;

/// Lớp API tương thích Nextcloud cho client di động và desktop
/// (docs/spec-nextcloud-compat.md).
#[derive(Debug, Clone, Section)]
pub struct NextcloudConfig {
    /// `false`: không đăng ký route nào của lớp tương thích (`status.php`, Login
    /// Flow v2, OCS, WebDAV) và app password đã cấp không còn được chấp nhận.
    #[env("NEXTCLOUD_COMPAT", default = true)]
    pub enabled: bool,
    /// Luồng đăng nhập Login Flow v2 hết hạn sau số phút này, kể cả khi đã được
    /// duyệt nhưng client chưa lấy app password.
    #[env("NEXTCLOUD_LOGIN_FLOW_TTL_MINUTES", default = 30)]
    pub login_flow_ttl_minutes: i64,
}

impl NextcloudConfig {
    pub fn current() -> Self {
        laravel::config().section::<Self>().clone()
    }
}
