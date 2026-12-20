use laravel::db::Transaction;

// `role`: `storage` (holds files) or `cache` (a local disk that fronts remote SFTP/FTP/WebDAV disks).
// `remote_syncs`: work still owed to a remote disk, one row per path. `upload` rows point at the
// cache file (`cache_path`) holding the bytes; the row keeps that file from eviction until
// `RemoteSyncJob` has pushed it. `delete` rows remove the path on the remote. A row is deleted once done.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("storage_disks", |table| {
            table.string("role").default("storage");
        })
        .await?;

    tx.schema()
        .create("remote_syncs", |table| {
            table.id();
            table.foreign_id("disk_id").references("storage_disks").cascade_on_delete();
            table.string("path");
            table.string("status");
            table.string("cache_path").nullable();
            table.big_integer("size").default(0);
            // Bumped by every write; the sync job only clears a row whose revision it pushed.
            table.big_integer("revision").default(0);
            table.big_integer("attempts").default(0);
            table.text("last_error").nullable();
            table.timestamp("next_attempt_at").nullable();
            table.timestamps();
            table.unique(["disk_id", "path"]);
            table.index(["next_attempt_at"]);
        })
        .await
}
