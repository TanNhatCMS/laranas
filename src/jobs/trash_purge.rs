use laravel::queue::{Queueable, job};

use crate::services::trash_purge::{SystemClock, TrashPurger};

/// Xoa vinh vien item trong thung rac qua han 30 ngay (Req 9.5, 9.7, 9.9).
/// Chay moi ngay mot lan (xem `console::schedule`).
#[derive(Queueable)]
pub struct TrashPurgeJob;

#[job]
impl TrashPurgeJob {
    pub async fn handle(self) -> laravel::Result<()> {
        TrashPurger::run(&SystemClock).await?;
        Ok(())
    }
}
