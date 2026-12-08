use laravel::db::AnyTransaction;

// Danh sach Storage_Disk (Req 1.1). `config` la JSON theo driver; secret S3
// khong bao gio duoc tra ra API/log.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("storage_disks", |table| {
            table.id();
            table.string("name");
            // "local" | "s3"
            table.string("driver");
            table.json("config");
            table.boolean("is_default").default(false);
            table.boolean("is_enabled").default(true);
            table.boolean("read_only").default(false);
            // "online" | "degraded" | "offline"
            table.string("health_status").default("online");
            table.text("health_message").nullable();
            table.timestamp("health_checked_at").nullable();
            table.timestamps();
        })
        .await
}
