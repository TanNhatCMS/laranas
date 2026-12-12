use laravel::db::Transaction;

// Bang mac dinh cua `spatie-laravel-suspicious-login` chi index vai cot co ban;
// `ip_address` va `risk_score` them vao de loc bang SQL (F11). Nullable: dong
// do thu vien ghi khong co hai gia tri nay van hop le.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    spatie_suspicious_login::migrate(tx).await?;
    // Bo qua cot da ton tai (CSDL da them tay), nhu migration `activity_log`.
    let has_ip = tx.schema().has_column("suspicious_login_attempts", "ip_address").await?;
    let has_risk = tx.schema().has_column("suspicious_login_attempts", "risk_score").await?;
    if has_ip && has_risk {
        return Ok(());
    }
    tx.schema()
        .alter("suspicious_login_attempts", |table| {
            if !has_ip {
                table.string("ip_address").nullable();
                table.index(["ip_address", "observed_at"]).name("suspicious_login_attempts_ip_observed_idx");
            }
            if !has_risk {
                table.integer("risk_score").nullable();
            }
        })
        .await
}
