use laravel::db::Transaction;

// Moi lan xoa `changes` cu (P6) ghi mot dong: moi dong `changes` co
// `id <= pruned_through` da bi xoa. Cursor nho hon MAX(pruned_through) la qua
// cu, client nhan 410 va dong bo lai tu dau.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("change_prunes", |table| {
            table.id();
            table.big_integer("pruned_through");
            table.big_integer("deleted");
            table.timestamp("created_at");
        })
        .await
}
