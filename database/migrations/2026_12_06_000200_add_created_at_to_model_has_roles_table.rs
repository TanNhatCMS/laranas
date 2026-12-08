use laravel::db::AnyTransaction;

// `schema::migrate` cua thu vien khong tao `model_has_roles.created_at`; ban cu
// viet tay co cot nay (`listFoldersOfUser` sort theo no). CSDL hien co da co cot
// -> khong lam gi. Cai moi -> them cot.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    if tx.schema().has_column("model_has_roles", "created_at").await? {
        return Ok(());
    }
    tx.schema()
        .alter("model_has_roles", |table| {
            table.timestamp("created_at").use_current();
        })
        .await
}
