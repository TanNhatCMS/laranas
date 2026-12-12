use laravel::db::Transaction;

// Chunk store (docs/ke-hoach-delta-sync.md, P1): moi hang la mot chunk vat ly,
// khoa theo SHA-256 cua bytes goc. `disk_id = NULL` la Default_Disk, giong
// `files.disk_id`. `orphaned_at` danh dau luc `ref_count` ve 0 de GC co an han.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("blobs", |table| {
            table.string("hash").length(64).primary();
            table.big_integer("size");
            table
                .foreign_id("disk_id")
                .nullable()
                .references("storage_disks")
                .null_on_delete();
            table.string("storage_path");
            table.string("encoding").default("identity");
            table.big_integer("ref_count").default(0);
            table.timestamp("orphaned_at").nullable();
            table.timestamp("last_read_at").nullable();
            table.timestamps();
            table.index(["ref_count", "orphaned_at"]);
        })
        .await
}
