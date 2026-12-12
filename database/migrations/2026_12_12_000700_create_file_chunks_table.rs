use laravel::db::Transaction;

// Manifest cua noi dung HIEN TAI cua file (P4). Chi co khi noi dung den tu
// delta upload hoac da duoc chia lazily khi client hoi manifest; moi duong
// ghi noi dung khac xoa no (va tra tham chieu blob).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("file_chunks", |table| {
            table.foreign_id("file_id").constrained().cascade_on_delete();
            table.integer("chunk_index");
            table.string("chunk_hash").length(64);
            table.integer("chunk_size");
            table.primary(["file_id", "chunk_index"]);
            table.index(["chunk_hash"]);
            table.foreign(["chunk_hash"]).references("blobs", ["hash"]);
        })
        .await
}
