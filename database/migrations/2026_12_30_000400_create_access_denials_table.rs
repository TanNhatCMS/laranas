use laravel::db::Transaction;

// Requests answered 403, counted per hour, user and network.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("access_denials", |table| {
            table.id();
            table.timestamp("hour");
            table.foreign_id("user_id").nullable().constrained().cascade_on_delete();
            table.string("network");
            table.big_integer("hits").default(0);
            table.string("last_path");
            table.timestamps();
            table.index(["user_id"]);
        })
        .await?;
    // Guests have no user id, and NULLs never conflict in a plain unique index.
    tx.query(
        "CREATE UNIQUE INDEX access_denials_bucket_unique \
         ON access_denials (hour, COALESCE(user_id, 0), network)",
    )
    .statement()
    .await?;
    Ok(())
}
