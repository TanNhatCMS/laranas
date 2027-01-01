use laravel::db::{Driver, Transaction};

// When a custom role or a system permission given to a user stops counting. The permission library's
// own tables stay as they are.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("access_expirations", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("role_id").nullable().constrained().cascade_on_delete();
            table
                .foreign_id("permission_id")
                .nullable()
                .constrained()
                .cascade_on_delete();
            table.timestamp("expires_at");
            table.timestamps();
            table.unique(["user_id", "role_id"]);
            table.unique(["user_id", "permission_id"]);
            table.index(["role_id"]);
            table.index(["permission_id"]);
            table.index(["expires_at"]);
        })
        .await?;
    if tx.driver() == Driver::Postgres {
        tx.query(
            "ALTER TABLE access_expirations ADD CONSTRAINT access_expirations_one_target_check \
             CHECK ((role_id IS NULL) <> (permission_id IS NULL))",
        )
        .statement()
        .await?;
    }
    Ok(())
}
