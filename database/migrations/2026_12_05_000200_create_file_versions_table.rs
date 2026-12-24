use laravel::db::Transaction;

// Phien ban file (Req 7). `size` la string giong `files.size`. `storage_path`
// la object rieng, tach khoi file song.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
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
            // NULL when `chunked`: the content is in `version_chunks`, not in an object of its own.
            table.string("storage_path").nullable();
            table.boolean("chunked").default(false);
            table
                .foreign_id("created_by")
                .references("users")
                .cascade_on_delete();
            table.unique(["file_id", "version_number"]);
            table.timestamp("created_at").use_current();
        })
        .await
}
