use laravel::db::Transaction;

// Danh sach Storage_Disk (Req 1.1). `config` la JSON theo driver; secret S3
// khong bao gio duoc tra ra API/log.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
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
            // "hot" | "cold": `ChunkTierJob` moves chunks only old versions use to a cold disk.
            table.string("tier").default("hot");
            // "storage" (holds files) | "cache" (a local disk in front of the remote ones)
            table.string("role").default("storage");
            // Most bytes LaraNAS may store here; NULL = no limit.
            table.big_integer("quota_bytes").nullable();
            // What the disk was made from (`minio`, `r2`, ...): how its usage is read, and the
            // settings of that usage API.
            table.string("provider").nullable();
            table.json("provider_config").nullable();
            table.timestamps();
        })
        .await
}
