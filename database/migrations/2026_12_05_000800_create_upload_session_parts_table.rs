use laravel::db::AnyTransaction;

// Manh da nhan cua 1 phien upload. Unique (upload_session_id, part_index)
// khien gui lai cung 1 manh la thay the, khong tao ban sao (Req 11.2).
// Bang chi co `created_at` theo design.md.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("upload_session_parts", |table| {
            table.id();
            table
                .foreign_id("upload_session_id")
                .constrained()
                .cascade_on_delete();
            table.integer("part_index");
            table.string("temp_path");
            table.timestamp("created_at").nullable();
            table.unique(["upload_session_id", "part_index"]);
        })
        .await
}
