use laravel::db::Transaction;

// `checksum_sha256` cua negotiation thanh tuy chon (P5): moi chunk da duoc kiem
// hash khi nhan, nen client web khong phai bam ca file mot lan nua.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("chunk_negotiations", |table| {
            table.string("checksum_sha256").length(64).nullable().change();
        })
        .await
}
