use laravel::db::AnyTransaction;

// @mention trong comment. Xoa comment hoac user duoc mention -> xoa dong (cascade).
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("comment_mentions", |table| {
            table.id();
            table
                .foreign_id("comment_id")
                .constrained()
                .cascade_on_delete();
            table
                .foreign_id("mentioned_user_id")
                .references("users")
                .cascade_on_delete();
            table.index(["mentioned_user_id"]);
            table.timestamp("created_at").nullable();
        })
        .await
}
