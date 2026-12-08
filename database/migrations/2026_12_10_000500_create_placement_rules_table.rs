use laravel::db::AnyTransaction;

// Quy tac dat file moi vao disk theo folder hoac Shared_Drive (Req 4.11).
// Dung mot trong hai `folder_id` / `shared_drive_id` duoc kiem o service.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("placement_rules", |table| {
            table.id();
            table
                .foreign_id("folder_id")
                .nullable()
                .references("folders")
                .cascade_on_delete();
            table
                .foreign_id("shared_drive_id")
                .nullable()
                .references("shared_drives")
                .cascade_on_delete();
            table.foreign_id("disk_id").references("storage_disks");
            table.timestamps();
        })
        .await
}