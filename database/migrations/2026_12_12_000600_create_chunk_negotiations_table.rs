use laravel::db::Transaction;

// Delta upload (docs/ke-hoach-delta-sync.md, P4). Mot negotiation la mot lan
// client hoi "can gui chunk nao" cho noi dung moi cua mot file; cac chunk
// cua no nam o `negotiation_chunks` (`needed` = phai gui bytes, `received` =
// da gui). Xoa khi commit hoac het han.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("chunk_negotiations", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.big_integer("folder_id");
            table
                .foreign_id("file_id")
                .nullable()
                .references("files")
                .cascade_on_delete();
            table.string("name");
            table.big_integer("size");
            // Optional: every chunk is checked on arrival, so the web client does not hash the file again.
            table.string("checksum_sha256").length(64).nullable();
            table.big_integer("base_version").nullable();
            table.timestamp("expires_at");
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("negotiation_chunks", |table| {
            table
                .foreign_id("chunk_negotiation_id")
                .constrained()
                .cascade_on_delete();
            table.integer("chunk_index");
            table.string("chunk_hash").length(64);
            table.integer("chunk_size");
            table.boolean("needed").default(false);
            table.boolean("received").default(false);
            table.primary(["chunk_negotiation_id", "chunk_index"]);
            table.index(["chunk_hash"]);
        })
        .await
}
