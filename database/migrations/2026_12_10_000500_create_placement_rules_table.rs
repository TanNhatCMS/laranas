use laravel::db::{Driver, Transaction};

// Quy tac dat file moi vao disk theo folder hoac Shared_Drive (Req 4.11).
// Dung mot trong hai `folder_id` / `shared_drive_id` duoc kiem o service.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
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
            table.unique(["folder_id"]);
            table.unique(["shared_drive_id"]);
        })
        .await?;
    // `services::placement::store_rule` checks both rules; the database keeps them for concurrent
    // writes. SQLite cannot add a CHECK to an existing table.
    if tx.driver() == Driver::Postgres {
        tx.query(
            "ALTER TABLE placement_rules ADD CONSTRAINT placement_rules_one_target_check \
             CHECK ((folder_id IS NULL) <> (shared_drive_id IS NULL))",
        )
        .statement()
        .await?;
    }
    Ok(())
}
