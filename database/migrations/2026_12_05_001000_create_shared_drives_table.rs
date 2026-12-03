use laravel::db::AnyTransaction;

// Shared drive: thanh vien xac dinh qua tien to cua `root_folder_id`; bang
// `folders` khong doi. Xoa folder goc / user tao -> xoa drive (cascade).
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("shared_drives", |table| {
            table.id();
            table.string("name");
            table
                .foreign_id("root_folder_id")
                .references("folders")
                .cascade_on_delete();
            table
                .foreign_id("created_by")
                .references("users")
                .cascade_on_delete();
            table.timestamps();
        })
        .await
}
