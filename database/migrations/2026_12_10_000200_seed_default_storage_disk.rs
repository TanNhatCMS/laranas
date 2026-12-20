use laravel::db::Transaction;

// Cung file voi `services::default_disk_seed`; migration phai tu du (test crate tu bien dich migration).
// `dead_code`: bản nhúng này chỉ gọi `ensure_default_disk_in`; `ensure_default_disk` dành cho lúc khởi động.
#[allow(clippy::duplicate_mod, dead_code)]
#[path = "../../src/services/default_disk_seed.rs"]
mod default_disk_seed;

// Tao dung mot Default_Disk tu `FILESYSTEM_DISK` / `AWS_*` (Req 1.2, 7.1).
// Logic nam o `ensure_default_disk_in` (dung chung voi luc khoi dong). Doc qua
// config cua framework (`.env` khong duoc export vao process env) nen
// migration phai chay trong app da boot. Khong dung `files`/`folders`: file
// cu giu `disk_id = NULL` = Default_Disk (Req 7.6). Thong tin dang nhap S3
// khong luu vao DB; disk mac dinh tiep tuc doc chung tu env.
// Seed ghi qua chính `tx`, không qua kết nối mặc định: chỉ truy vấn trên cùng kết nối
// với giao dịch của migration mới gia nhập giao dịch đó, mà test còn chạy các migration
// trên một kết nối khác (SQLite khi đó đã giữ khóa ghi). Rollback migration thì bỏ luôn
// dòng disk vừa tạo.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    default_disk_seed::ensure_default_disk_in(tx).await.map(|_| ())
}
