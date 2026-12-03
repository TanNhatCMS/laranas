mod db_seed;
mod inspire;
mod seed_admin;
/// Logic seed dung chung (`seed_base`/`seed_demo`): `pub` de test goi
/// truc tiep duoc (`app::console::seed_common::...`).
pub mod seed_common;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.command("inspire").hourly();
    // Req 9.9: xoa vinh vien item thung rac qua han, moi ngay mot lan.
    schedule.job(crate::jobs::TrashPurgeJob).daily();
}
