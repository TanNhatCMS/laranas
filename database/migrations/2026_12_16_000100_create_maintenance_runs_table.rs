use laravel::db::Transaction;

// Mot dong cho moi lan chay `chunks:gc` / `chunks:reconcile` / `chunks:tier` (job hoac lenh console).
// Dashboard admin doc dong moi nhat theo `task`. `report` la JSON cua bao cao, `error` la loi khi that bai.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("maintenance_runs", |table| {
            table.id();
            table.string("task");
            table.boolean("succeeded");
            table.text("report").nullable();
            table.text("error").nullable();
            table.timestamp("started_at");
            table.timestamp("finished_at");
            table.index(["task", "finished_at"]);
        })
        .await
}
