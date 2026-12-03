use laravel::db::AnyTransaction;

// Migration goc doi `files.name` -> nullable. Cot da tao nullable ngay tu
// migration tao bang (2024_07_18_142328) nen o day chi khai lai dinh nghia
// de giu dung lich su migration; khong doi du lieu.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("files", |table| {
            table.string("name").nullable().change();
        })
        .await
}
