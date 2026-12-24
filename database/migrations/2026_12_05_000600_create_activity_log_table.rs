use laravel::db::Transaction;

// Nhat ky hoat dong (Requirement 12), append-only. Ten bang `activity_log` khop
// laravel-activitylog-rust (docs/spatie-rust/laravel-activitylog-rust.md):
// - properties la JSON; ID da hinh (subject_id / causer_id) la TEXT, khong phai so,
//   vi Reference_Doc ghi "Polymorphic IDs are text".
// - Danh sach cot day du cua crate chua duoc xac nhan (xem compatibility report);
//   giu cac cot Spatie (log_name, description, subject_*, causer_*, properties).
// Khong co FK: log phai song sau khi file/user bi xoa.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("activity_log", |table| {
            table.id();
            table.string("log_name").nullable().index();
            table.text("description");
            table.string("subject_type").nullable();
            table.string("subject_id").nullable();
            table.string("causer_type").nullable();
            table.string("causer_id").nullable();
            table.json("properties").nullable();
            table.string("event").nullable();
            table.json("attribute_changes").nullable();
            table.timestamps();
            table
                .index(["subject_type", "subject_id"])
                .name("activity_log_subject_index");
            table
                .index(["causer_type", "causer_id"])
                .name("activity_log_causer_index");
            table.index(["created_at"]);
        })
        .await
}
