mod access;
mod chunks;
mod db_seed;
mod inspire;
mod seed_admin;
/// Logic seed dung chung (`seed_base`/`seed_demo`): `pub` de test goi
/// truc tiep duoc (`app::console::seed_common::...`).
pub mod seed_common;
mod thumbnails;

use laravel::config::Config;
use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule, config: &Config) {
    schedule.command("inspire").hourly();
    // Req 9.9: xoa vinh vien item thung rac qua han, moi ngay mot lan.
    schedule.job(crate::jobs::TrashPurgeJob).daily();
    // Quyền có thời hạn: gỡ hẳn phần đã hết hạn và ghi nhật ký.
    schedule.job(crate::jobs::AccessExpiryJob).hourly();
    // Req 11.6: het han phien upload chia manh khong hoat dong 24 gio.
    schedule.job(crate::jobs::UploadSessionExpiryJob).hourly();
    // Luồng Login Flow v2 của client Nextcloud quá thời gian sống.
    schedule.job(crate::jobs::LoginFlowCleanupJob).daily();
    // Req 3.1: kiem tra suc khoe cac Storage_Disk dang bat, moi 5 phut.
    schedule.job(crate::jobs::DiskHealthCheckJob).every_five_minutes();
    // O tu xa (SFTP/FTP/WebDAV): day cac ghi con cho trong cache, ke ca hang dang cho backoff.
    schedule.job(crate::jobs::RemoteSyncJob).every_minute();
    // Delta sync P6: GC chunk + prune `changes`, doi soat, phan tang lanh.
    schedule.job(crate::jobs::ChunkGcJob).daily_at("02:30");
    schedule.job(crate::jobs::ChunkTierJob).daily_at("03:30");
    schedule.job(crate::jobs::ChunkReconcileJob).weekly();
    crate::modules::health::schedule(schedule, config);
    crate::modules::suspicious_login::schedule(schedule, config);
}
