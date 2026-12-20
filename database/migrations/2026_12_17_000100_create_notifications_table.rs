use laravel::db::Transaction;

// In-app notifications written by the `database` notification channel (`src/notifications.rs`).
// One row per recipient; `read_at` is NULL until the user marks it read.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("notifications", |table| {
            table.id();
            table.foreign_id("user_id").references("users").cascade_on_delete();
            table.string("kind");
            table.string("title");
            table.text("body").nullable();
            table.string("url").nullable();
            table.timestamp("read_at").nullable();
            table.timestamp("created_at");
            table.index(["user_id", "read_at"]);
            table.index(["user_id", "created_at"]);
        })
        .await
}
