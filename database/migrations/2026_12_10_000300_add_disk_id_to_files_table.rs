use laravel::db::AnyTransaction;

// `disk_id = NULL` nghia la Default_Disk, nen file hien co khong can backfill
// (Req 4.1, 7.6).
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("files", |table| {
            table
                .foreign_id("disk_id")
                .nullable()
                .references("storage_disks")
                .null_on_delete();
        })
        .await
}