use laravel::db::Transaction;

// `files.version` la etag cho optimistic lock (tang moi lan file doi);
// `checksum_sha256` la cua noi dung hien tai (NULL cho file cu, chua tinh).
// `file_versions.chunked` = noi dung phien ban nam trong `version_chunks`.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("files", |table| {
            table.big_integer("version").default(1);
            table.string("checksum_sha256").length(64).nullable();
        })
        .await?;
    tx.schema()
        .alter("file_versions", |table| {
            table.boolean("chunked").default(false);
        })
        .await
}
