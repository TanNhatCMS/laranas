use laravel::db::Transaction;

// Phien ban luu bang chunk (`chunked = true`) khong co object rieng nen
// `storage_path` la NULL; ban cu van giu `versions/{file_id}/{n}`.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("file_versions", |table| {
            table.string("storage_path").nullable().change();
        })
        .await
}
