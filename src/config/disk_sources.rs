use laravel::config::Section;

/// Nguon o dia do he thong khai bao (khong tu thanh o dia). Admin chon mot
/// nguon trong "Them o dia"; khoa bi mat chi nam o day, khong nhap tren giao dien.
///
/// `DISK_SOURCES` la mang JSON, vi du:
/// `[{"key":"rustfs","kind":"rustfs","endpoint":"http://127.0.0.1:9000","bucket":"laranas",
///    "access_key":"..","secret_key":".."}]`. Xem `services::disk_sources`.
#[derive(Debug, Clone, Section)]
pub struct DiskSourcesConfig {
    #[env("DISK_SOURCES")]
    pub raw: Option<String>,
}
