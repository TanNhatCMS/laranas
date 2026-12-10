use laravel::db::AnyTransaction;

// Bang do ung dung so huu (provider health dang ky voi `.without_migrations()`).
// Cung hinh dang voi migration cua `spatie-laravel-health`, de `HealthHistory`
// dung nguyen trang.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    if tx.schema().has_table("health_history").await? {
        return Ok(());
    }
    tx.schema()
        .create("health_history", |table| {
            table.id();
            table.big_integer("finished_at").index();
            table.text("snapshot");
        })
        .await
}
