use laravel::db::AnyTransaction;

// Chi muc noi dung van ban cua file txt/pdf/docx (Req 13.3). `content` la van
// ban da bo dau + lowercase de tim kiem khong phan biet dau. Xoa file -> xoa
// hang chi muc (cascade).
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("file_contents", |table| {
            table
                .foreign_id("file_id")
                .constrained()
                .cascade_on_delete();
            table.text("content");
            table.timestamp("indexed_at").nullable();
            table
                .primary(["file_id"])
                .name("file_contents_file_id_primary");
        })
        .await
}
