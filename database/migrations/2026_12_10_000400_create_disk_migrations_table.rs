use laravel::db::AnyTransaction;

// Tien trinh di chuyen du lieu giua hai Storage_Disk (Req 5.2).
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("disk_migrations", |table| {
            table.id();
            table
                .foreign_id("source_disk_id")
                .references("storage_disks");
            table
                .foreign_id("target_disk_id")
                .references("storage_disks");
            // "queued" | "running" | "cancelled" | "completed" | "failed"
            table.string("status").default("queued");
            table.big_integer("total_files").default(0_i64);
            table.big_integer("moved_files").default(0_i64);
            table.big_integer("failed_files").default(0_i64);
            table.big_integer("bytes_moved").default(0_i64);
            table.timestamp("started_at").nullable();
            table.timestamp("finished_at").nullable();
            table.timestamps();
        })
        .await
}