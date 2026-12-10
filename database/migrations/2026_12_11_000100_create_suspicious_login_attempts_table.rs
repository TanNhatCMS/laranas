use laravel::db::AnyTransaction;

// Bang mac dinh cua `spatie-laravel-suspicious-login` chi index vai cot co ban;
// `ip_address` va `risk_score` them vao de loc bang SQL (F11). Nullable: dong
// do thu vien ghi khong co hai gia tri nay van hop le.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    spatie_suspicious_login::migrate(tx).await?;
    tx.schema()
        .alter("suspicious_login_attempts", |table| {
            table.string("ip_address").nullable();
            table.integer("risk_score").nullable();
            table.index(["ip_address", "observed_at"]).name("suspicious_login_attempts_ip_observed_idx");
        })
        .await
}
