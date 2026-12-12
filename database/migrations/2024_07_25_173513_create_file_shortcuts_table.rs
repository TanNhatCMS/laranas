use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("file_shortcuts", |table| {
            table.id();
            table
                .foreign_id("user_id")
                .constrained()
                .cascade_on_delete();
            table
                .foreign_id("file_id")
                .constrained()
                .cascade_on_delete();
            table.unique(["user_id", "file_id"]);
            table.timestamps();
        })
        .await
}
