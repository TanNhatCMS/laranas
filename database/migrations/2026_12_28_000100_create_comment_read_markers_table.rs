use laravel::db::Transaction;

// Dấu "đã đọc bình luận" của từng user trên một file (docs/spec-nextcloud-compat.md NC-17):
// `oc:readMarker` trên DAV comments ghi bảng này, `oc:comments-unread` của PROPFIND đọc nó.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("comment_read_markers", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("file_id").constrained().cascade_on_delete();
            table.timestamp("read_at");
            table.timestamps();
            table.unique(["user_id", "file_id"]);
            table.index(["file_id"]);
        })
        .await
}
