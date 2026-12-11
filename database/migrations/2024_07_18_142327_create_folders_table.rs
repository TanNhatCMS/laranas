use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("folders", |table| {
            table.id();
            table.string("name");
            // `permission` goc la SET (MySQL-only) -> VARCHAR luu CSV
            // ('create,read,update,delete', mac dinh 'read').
            table
                .string("permission")
                .nullable()
                .default("read");
            table
                .foreign_id("folder_id")
                .nullable()
                .constrained()
                .cascade_on_delete();
            table.unique(["name", "folder_id"]);
            table.soft_deletes();
            table.timestamps();
        })
        .await
}
