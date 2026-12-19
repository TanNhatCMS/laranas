use laravel::db::Transaction;

// `quota_bytes`: gioi han dung luong LaraNAS duoc luu len disk (NULL = khong gioi han).
// `provider`: loai nguon tao disk (`minio`, `rustfs`, `r2`, ...), chon cach doc dung luong.
// `provider_config`: tham so rieng cua API dung luong (R2: `account_id` + token da ma hoa).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("storage_disks", |table| {
            table.big_integer("quota_bytes").nullable();
            table.string("provider").nullable();
            table.json("provider_config").nullable();
        })
        .await
}
