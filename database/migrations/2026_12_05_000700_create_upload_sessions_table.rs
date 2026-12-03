use laravel::db::AnyTransaction;

// Phien upload chia manh (chunked upload) — xem design.md "Data Models".
// `status` in_progress | completed | expired; `last_activity_at` la moc de
// quet het han 24h. `declared_size` la tong byte khai bao luc init.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("upload_sessions", |table| {
            table.id();
            table
                .foreign_id("user_id")
                .constrained()
                .cascade_on_delete();
            table
                .foreign_id("folder_id")
                .constrained()
                .cascade_on_delete();
            table.string("file_name");
            table.big_integer("declared_size");
            table.integer("part_size");
            table
                .enumeration("status", ["in_progress", "completed", "expired"])
                .default("in_progress");
            table.timestamp("last_activity_at");
            // Tra cuu phien theo user + trang thai; quet het han theo moc hoat dong.
            table.index(["user_id", "status"]);
            table.index(["status", "last_activity_at"]);
            table.timestamps();
        })
        .await
}
