use laravel::config::Section;

/// Gioi han upload (multipart) — xem `.bangiao/ke-hoach-body-accept.md` §2.
/// - `UPLOAD_MAX_SIZE_MB` (MiB, mac dinh 100): gan `LimitUploads` vao nhom `web` (xem `src/app.rs`).
///   Framework mac dinh chi 16 MiB (`LimitUploads::DEFAULT`); `LimitBody` (body JSON) giu 2 MiB.
/// - Gioi han tinh tren TOAN BO body multipart (ke ca framing), khong phai rieng file:
///   file dung 100 MiB se thanh body ~100 MiB + vai tram byte -> 413.
/// - Chi can `#[derive(Section)]`: macro tu dang ky section de framework
///   doc tu env khi khoi tao (giong `JwtConfig`). `#[config::section]` chi
///   dung cho section builtin cua framework, khong dung cho type tu dinh
///   nghia — gan no vao day se loi compile `__Builtin` (ke-hoach §2.2
///   buoc 2 ghi sai cho nay).
#[derive(Debug, Clone, Section)]
pub struct UploadConfig {
    #[env("UPLOAD_MAX_SIZE_MB", default = 100)]
    pub max_size_mb: usize,
    /// So File_Version toi da giu cho moi file (Req 7.3).
    #[env("FILE_VERSIONS_LIMIT", default = 20)]
    pub max_file_versions: usize,
}
