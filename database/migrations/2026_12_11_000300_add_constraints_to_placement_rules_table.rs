use laravel::db::{Driver, Transaction};

// `services::placement::store_rule` da kiem "dung mot dich" va trung lap; CSDL
// giu cung hai luat do de ghi dong thoi hay ghi ngoai service khong lot qua.
// Unique tren cot nullable van cho nhieu NULL (PG va SQLite). CHECK chi them tren
// Postgres: SQLite khong ALTER TABLE ADD CONSTRAINT duoc.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("placement_rules", |table| {
            table.unique(["folder_id"]).name("placement_rules_folder_id_unique");
            table
                .unique(["shared_drive_id"])
                .name("placement_rules_shared_drive_id_unique");
        })
        .await?;
    if tx.driver() == Driver::Postgres {
        tx.query(
            "ALTER TABLE placement_rules ADD CONSTRAINT placement_rules_one_target_check \
             CHECK ((folder_id IS NULL) <> (shared_drive_id IS NULL))",
        )
        .statement()
        .await?;
    }
    Ok(())
}
