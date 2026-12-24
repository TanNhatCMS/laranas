use laravel::db::Transaction;

// Nhat ky thay doi cho dong bo (docs/ke-hoach-delta-sync.md, P3). `id` la
// cursor. `folder_id` / `previous_folder_id` khong co FK: nhat ky phai giu
// duoc dong cua folder da xoa vinh vien. Quyen doc loc theo hai cot nay.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("changes", |table| {
            table.id();
            table.big_integer("folder_id");
            table.big_integer("previous_folder_id").nullable();
            // The parent of a changed folder, so whoever has it open sees the change. NULL for files.
            table.big_integer("parent_folder_id").nullable();
            table.string("item_type").length(16);
            table.big_integer("item_id");
            table.string("action").length(16);
            table.big_integer("version").nullable();
            table
                .foreign_id("actor_id")
                .nullable()
                .references("users")
                .null_on_delete();
            table.timestamp("created_at").use_current();
            table.index(["folder_id", "id"]);
            table.index(["previous_folder_id"]);
            table.index(["parent_folder_id"]);
        })
        .await
}
