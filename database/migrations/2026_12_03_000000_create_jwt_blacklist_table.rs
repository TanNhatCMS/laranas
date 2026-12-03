use laravel::db::AnyTransaction;

// Blacklist JWT (logout/refresh thu hồi token) — xem ke-hoach-jwt §3.4.
// Dat trong DB thay vi Redis: Redis tren VM chay `--save '' --appendonly
// no` nen mat du lieu khi restart, se hoi sinh token da thu hoi. Goc cung
// luu blacklist trong cache DB (`CACHE_STORE=database`).
//
// `expires_at` = `iat + JWT_REFRESH_TTL` cho MOI row (ca logout lan
// refresh): sau moc nay token cu khong dung duoc o dau nua (het `exp` tu
// lau + het cua so refresh) nen row co the xoa an toan (lazy cleanup).
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("jwt_blacklist", |table| {
            table.id();
            table.string("jti");
            table
                .foreign_id("user_id")
                .constrained()
                .cascade_on_delete();
            table.timestamp("expires_at");
            table.unique(["jti"]);
            table.timestamps();
        })
        .await
}
