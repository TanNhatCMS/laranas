use laravel::db::{Driver, Transaction};

// Relations between a user and a folder or a file (docs/superpowers/specs/2026-12-30-rebac-thu-muc-design.md).
// Stored once where the item is shared; subfolders and files inherit when access is checked.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("access_grants", |table| {
            table.id();
            table.foreign_id("folder_id").nullable().constrained().cascade_on_delete();
            table.foreign_id("file_id").nullable().constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("relation");
            table
                .foreign_id("granted_by")
                .nullable()
                .references("users")
                .null_on_delete();
            table.timestamp("expires_at").nullable();
            table.timestamps();
            table.unique(["folder_id", "user_id"]);
            table.unique(["file_id", "user_id"]);
            table.index(["user_id"]);
            table.index(["granted_by"]);
            table.index(["expires_at"]);
        })
        .await?;
    // SQLite cannot add a CHECK to an existing table; `services::access_grants` keeps both rules.
    if tx.driver() == Driver::Postgres {
        tx.query(
            "ALTER TABLE access_grants ADD CONSTRAINT access_grants_one_target_check \
             CHECK ((folder_id IS NULL) <> (file_id IS NULL))",
        )
        .statement()
        .await?;
        tx.query(
            "ALTER TABLE access_grants ADD CONSTRAINT access_grants_relation_check \
             CHECK (relation IN ('admin', 'editor', 'viewer') AND (file_id IS NULL OR relation <> 'admin'))",
        )
        .statement()
        .await?;
    }
    // A restricted folder takes nothing from its parents except their admins.
    tx.schema()
        .alter("folders", |table| {
            table.boolean("is_restricted").default(false);
        })
        .await
}
