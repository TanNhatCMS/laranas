use laravel::db::{self, Transaction};

// Tải lên chia mảnh kiểu cũ của WebDAV: `MKCOL /remote.php/dav/uploads/{user}/{key}`
// (docs/spec-nextcloud-compat.md NC-7). `dav_key` là `key` của client, gắn phiên upload
// hiện có vào URL đó. Phần lớn phiên không qua WebDAV nên cột NULL và chỉ có giá trị là duy
// nhất theo (user_id, dav_key).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("upload_sessions", |table| {
            table.string("dav_key").length(64).nullable();
        })
        .await?;
    db::query!(
        tx,
        "CREATE UNIQUE INDEX upload_sessions_user_dav_key_unique \
         ON upload_sessions (user_id, dav_key) WHERE dav_key IS NOT NULL"
    )
    .statement()
    .await?;
    Ok(())
}
