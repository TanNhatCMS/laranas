use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("folder_shortcuts", |table| {
            table.id();
            table
                .foreign_id("user_id")
                .constrained()
                .cascade_on_delete();
            table
                .foreign_id("folder_id")
                .constrained()
                .cascade_on_delete();
            table.unique(["user_id", "folder_id"]);
            table.timestamps();
        })
        .await
}
