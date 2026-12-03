use laravel::db::AnyTransaction;

// Gan sao (Req 9.1). Unique (user, type, id) lam cho star/unstar idempotent.
// `starrable_type` = "file" | "folder" (morph, khong co FK).
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("file_stars", |table| {
            table.id();
            table
                .foreign_id("user_id")
                .constrained()
                .cascade_on_delete();
            table.string("starrable_type");
            table.big_integer("starrable_id");
            table.unique(["user_id", "starrable_type", "starrable_id"]);
            table.index(["starrable_type", "starrable_id"]);
            table.timestamp("created_at").use_current();
        })
        .await
}
