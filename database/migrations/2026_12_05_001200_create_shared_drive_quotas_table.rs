use laravel::db::AnyTransaction;

// Quota theo shared drive (Req 14.3). `user_quotas.user_id` la khoa chinh
// tro toi `users` nen khong dung duoc cho drive; bang rieng cung dang
// `user_quotas`, khoa chinh `shared_drive_id`, xoa drive thi xoa hang quota.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("shared_drive_quotas", |table| {
            table
                .foreign_id("shared_drive_id")
                .references("shared_drives")
                .cascade_on_delete();
            table
                .big_integer("quota_bytes")
                .default(16_106_127_360_i64);
            table.big_integer("used_bytes").default(0_i64);
            table.timestamp("updated_at").nullable();
            table
                .primary(["shared_drive_id"])
                .name("shared_drive_quotas_shared_drive_id_primary");
        })
        .await
}
