use laravel::db::AnyTransaction;

// Phien ban file (Req 7). `size` la string giong `files.size`. `storage_path`
// la object rieng, tach khoi file song.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("file_versions", |table| {
            table.id();
            table
                .foreign_id("file_id")
                .constrained()
                .cascade_on_delete();
            table.integer("version_number");
            table.string("size").default("0");
            table.string("content_hash");
            table.string("storage_path");
            table
                .foreign_id("created_by")
                .references("users")
                .cascade_on_delete();
            table.unique(["file_id", "version_number"]);
            table.timestamp("created_at").use_current();
        })
        .await
}
