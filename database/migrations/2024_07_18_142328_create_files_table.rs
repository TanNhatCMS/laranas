use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("files", |table| {
            table.id();
            table.string("name").nullable();
            table.string("path").nullable();
            table
                .enumeration("type", ["link", "document", "image", "video", "audio", "file"])
                .default("file");
            // Goc: `size` la string default 0 (giu nguyen de shape JSON khong doi;
            // handler serialize ra so khi parse duoc).
            table.string("size").default("0");
            table
                .foreign_id("folder_id")
                .constrained()
                .cascade_on_delete();
            table
                .foreign_id("user_id")
                .constrained()
                .cascade_on_delete();
            table.unique(["name", "folder_id"]);
            // Goes up on every change: the etag of the optimistic lock.
            table.big_integer("version").default(1);
            // Of the current content; NULL while it has not been computed.
            table.string("checksum_sha256").length(64).nullable();
            table.soft_deletes();
            table.timestamps();
        })
        .await
}
