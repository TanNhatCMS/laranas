use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("redirect_rules", |table| {
            table.id();
            table.string("source").unique();
            table.text("target");
            table.integer("status");
            table.timestamps();
        })
        .await
}
