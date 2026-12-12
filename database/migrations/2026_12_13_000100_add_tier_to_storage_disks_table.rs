use laravel::db::Transaction;

// Phan tang luu tru (docs/ke-hoach-delta-sync.md, P6): `hot` (mac dinh) hoac
// `cold`. Job `ChunkTierJob` chuyen chunk chi thuoc phien ban cu, lau khong
// doc, sang disk `cold`.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("storage_disks", |table| {
            table.string("tier").default("hot");
        })
        .await
}
