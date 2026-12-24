use laravel::db::Transaction;

// Set by an admin to lock an account: the user cannot sign in, refresh a token or use a session.
// NULL means the account is active.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.timestamp("disabled_at").nullable();
        })
        .await
}
