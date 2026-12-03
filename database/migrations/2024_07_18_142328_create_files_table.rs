use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("files", |table| {
            table.id();
            // Nullable ngay tu dau (migration #10 goc doi name -> nullable;
            // xem 2024_08_22_104722 — chi doi dinh nghia, khong doi du lieu).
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
            table.soft_deletes();
            table.timestamps();
        })
        .await
}
