mod cors;
mod database;
mod disk_sources;
mod filesystems;
mod jwt;
mod redis;
pub mod services;
mod sync;
mod uploads;

// Gate dung o noi can biet Redis co duoc cau hinh khong (vd chon driver
// cache/queue); giu public de khong chet code khi chua co caller.
pub use disk_sources::DiskSourcesConfig;
pub use jwt::JwtConfig;
pub use redis::redis_enabled;
pub use sync::SyncConfig;
pub use uploads::UploadConfig;
