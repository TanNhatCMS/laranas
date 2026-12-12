use laravel::db::Transaction;

// Cung file voi `services::default_disk_seed`; migration phai tu du (test crate tu bien dich migration).
#[allow(clippy::duplicate_mod)]
#[path = "../../src/services/default_disk_seed.rs"]
mod default_disk_seed;

// Tao dung mot Default_Disk tu `FILESYSTEM_DISK` / `AWS_*` (Req 1.2, 7.1).
// Logic nam o `ensure_default_disk` (dung chung voi luc khoi dong). Doc qua
// config cua framework (`.env` khong duoc export vao process env) nen
// migration phai chay trong app da boot. Khong dung `files`/`folders`: file
// cu giu `disk_id = NULL` = Default_Disk (Req 7.6). Thong tin dang nhap S3
// khong luu vao DB; disk mac dinh tiep tuc doc chung tu env.
// `scope`: cac truy van `db::` cua seed chay trong giao dich cua migration,
// rollback migration thi bo luon dong disk vua tao.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.scope(async |_tx| default_disk_seed::ensure_default_disk().await.map(|_| ()))
        .await
}
