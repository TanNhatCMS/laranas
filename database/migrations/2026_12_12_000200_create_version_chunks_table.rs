use laravel::db::Transaction;

// Manifest co thu tu cua mot File_Version: noi dung = ghep cac chunk theo
// `chunk_index`. Xoa blob dang duoc tham chieu bi FK chan.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("version_chunks", |table| {
            table
                .foreign_id("file_version_id")
                .references("file_versions")
                .cascade_on_delete();
            table.integer("chunk_index");
            table.string("chunk_hash").length(64);
            table.integer("chunk_size");
            table.primary(["file_version_id", "chunk_index"]);
            table.index(["chunk_hash"]);
            table.foreign(["chunk_hash"]).references("blobs", ["hash"]);
        })
        .await
}
