use laravel::db::AnyTransaction;

// Quota theo user (bang rieng, khong sua `users` — Req 5.3). `user_id` la
// khoa chinh; `quota_bytes` mac dinh 15 GiB = 16106127360; `used_bytes`
// cap nhat trong transaction (Req 8.4).
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("user_quotas", |table| {
            table
                .foreign_id("user_id")
                .constrained()
                .cascade_on_delete();
            table
                .big_integer("quota_bytes")
                .default(16_106_127_360_i64);
            table.big_integer("used_bytes").default(0_i64);
            table.timestamp("updated_at").nullable();
            table
                .primary(["user_id"])
                .name("user_quotas_user_id_primary");
        })
        .await
}
