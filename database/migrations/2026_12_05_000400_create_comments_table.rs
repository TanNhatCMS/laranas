use laravel::db::AnyTransaction;

// Comment tren file (Requirement 11). Xoa file/user -> xoa comment (cascade).
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("comments", |table| {
            table.id();
            table
                .foreign_id("file_id")
                .constrained()
                .cascade_on_delete();
            table
                .foreign_id("user_id")
                .constrained()
                .cascade_on_delete();
            table.text("body");
            table.timestamps();
            table.index(["file_id", "created_at"]);
        })
        .await
}
