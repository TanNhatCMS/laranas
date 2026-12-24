use laravel::db::{self, Transaction};

// PostgreSQL does not index foreign keys by itself: listing a folder, a user's files or a disk's
// files, and every cascading delete, read the whole table.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Same rule with the parent first, so one index serves both the listing and the name check.
    for table in ["folders", "files"] {
        tx.schema()
            .alter(table, |table| {
                table.drop_unique(["name", "folder_id"]);
                table.unique(["folder_id", "name"]);
            })
            .await?;
    }
    for (table, columns) in [
        ("files", &["user_id", "disk_id", "path"][..]),
        ("folder_shortcuts", &["folder_id"]),
        ("file_shortcuts", &["file_id"]),
        ("file_versions", &["created_by"]),
        ("comments", &["user_id"]),
        ("comment_mentions", &["comment_id"]),
        ("share_links", &["created_by"]),
        ("file_requests", &["folder_id", "created_by"]),
        ("shared_drives", &["root_folder_id"]),
        ("upload_sessions", &["folder_id"]),
        ("jwt_blacklist", &["user_id", "expires_at"]),
        ("refresh_tokens", &["user_id", "expires_at"]),
        ("blobs", &["disk_id"]),
        ("chunk_negotiations", &["user_id", "file_id", "expires_at"]),
        ("disk_indexes", &["folder_id", "user_id"]),
    ] {
        tx.schema()
            .alter(table, |table| {
                for column in columns {
                    table.index([*column]);
                }
            })
            .await?;
    }
    // Only the trash is ever searched by this column, and most rows are not in it.
    db::query!(
        tx,
        "CREATE INDEX files_trashed_index ON files (deleted_at) WHERE deleted_at IS NOT NULL"
    )
    .statement()
    .await?;
    db::query!(
        tx,
        "CREATE INDEX folders_trashed_index ON folders (deleted_at) WHERE deleted_at IS NOT NULL"
    )
    .statement()
    .await?;
    Ok(())
}
