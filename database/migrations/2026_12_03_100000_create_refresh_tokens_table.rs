use laravel::db::AnyTransaction;

// Refresh token (vong 2-token — xem ke-hoach-2token §3.5). Moi login /
// register sinh 1 row; moi lan xoay vong thu hoi row cu + insert row moi
// cung `sid` + cung `expires_at` tuyet doi (login + 14 ngay, khong truot).
//
// Chi luu SHA-256 hex cua `jti` refresh token (`jti_hash`), KHONG luu
// token tho, KHONG luu `jti` tho. `revoked_at` NULL = con hieu luc.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("refresh_tokens", |table| {
            table.id();
            table
                .foreign_id("user_id")
                .constrained()
                .cascade_on_delete();
            table.string("jti_hash");
            table.string("sid");
            table.timestamp("expires_at");
            table.timestamp("revoked_at").nullable();
            table.unique(["jti_hash"]);
            table.index(["sid"]);
            table.timestamps();
        })
        .await
}
