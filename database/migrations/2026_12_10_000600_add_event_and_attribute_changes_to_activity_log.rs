use laravel::db::AnyTransaction;

// `spatie-laravel-activitylog` ghi them `event` va `attribute_changes`; bang
// `activity_log` cua LaraNAS (2026_12_05_000600) khong co hai cot nay. Giu
// nullable: dong cu khong can backfill. Bo qua cot da ton tai (CSDL da them tay).
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    let has_event = tx.schema().has_column("activity_log", "event").await?;
    let has_changes = tx.schema().has_column("activity_log", "attribute_changes").await?;
    if has_event && has_changes {
        return Ok(());
    }
    tx.schema()
        .alter("activity_log", |table| {
            if !has_event {
                table.string("event").nullable();
            }
            if !has_changes {
                table.json("attribute_changes").nullable();
            }
        })
        .await
}
