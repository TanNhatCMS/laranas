use laravel::db::AnyTransaction;

// File request: chi luu SHA-256 hex cua token (`token_hash`), giong share_links.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("file_requests", |table| {
            table.id();
            table
                .foreign_id("folder_id")
                .references("folders")
                .cascade_on_delete();
            table.string("token_hash");
            table
                .foreign_id("created_by")
                .references("users")
                .cascade_on_delete();
            table.timestamp("expires_at").nullable();
            table.timestamp("created_at").nullable();
            table.unique(["token_hash"]);
        })
        .await
}
