use laravel::db::{self, Transaction};

// Sizes were strings (kept from the original MySQL schema), so every total had to read all its rows
// into the app. The code counted text that is not a whole number as 0; here it becomes 0.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    db::query!(
        tx,
        "UPDATE files SET size = '0' WHERE size = '' OR length(size) > 18 OR ltrim(size, '0123456789') <> ''"
    )
    .update()
    .await?;
    db::query!(
        tx,
        "UPDATE file_versions SET size = '0' WHERE size = '' OR length(size) > 18 OR ltrim(size, '0123456789') <> ''"
    )
    .update()
    .await?;
    for table in ["files", "file_versions"] {
        tx.schema()
            .alter(table, |table| {
                table
                    .big_integer("size")
                    .default(0)
                    .using(db::raw!("size::bigint"))
                    .change();
            })
            .await?;
    }
    Ok(())
}
