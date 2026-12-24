use laravel::db::Transaction;

// One run of "index what is already on this disk and give it to a user" (`services::disk_index`).
// `path` is the indexed directory relative to the disk root ("" = the whole disk).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("disk_indexes", |table| {
            table.id();
            table.foreign_id("disk_id").references("storage_disks").cascade_on_delete();
            table.text("path");
            table
                .foreign_id("folder_id")
                .nullable()
                .references("folders")
                .null_on_delete();
            table.foreign_id("user_id").references("users").cascade_on_delete();
            table.boolean("reassign").default(false);
            table.string("status").default("queued");
            table.big_integer("total_files").default(0);
            table.big_integer("indexed_files").default(0);
            table.big_integer("known_files").default(0);
            table.big_integer("reassigned_files").default(0);
            table.big_integer("failed_files").default(0);
            table.text("error").nullable();
            table.timestamp("started_at").nullable();
            table.timestamp("finished_at").nullable();
            table.timestamps();
            table.index(["disk_id", "status"]);
        })
        .await
}
