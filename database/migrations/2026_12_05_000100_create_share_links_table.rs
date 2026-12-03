use laravel::db::AnyTransaction;

// Share link (Req 6). Chi luu SHA-256 hex cua token (`token_hash`), KHONG luu
// token tho. `revoked_at` NULL = con hieu luc (thu hoi khong xoa row de giu
// dau vet). `shareable_type` = "file" | "folder" (morph, khong co FK).
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("share_links", |table| {
            table.id();
            table.string("token_hash");
            table.string("shareable_type");
            table.big_integer("shareable_id");
            table.enumeration("role", ["viewer", "editor"]);
            table.timestamp("expires_at").nullable();
            table.boolean("block_download").default(false);
            table
                .foreign_id("created_by")
                .references("users")
                .cascade_on_delete();
            table.timestamp("revoked_at").nullable();
            table.unique(["token_hash"]);
            table.index(["shareable_type", "shareable_id"]);
            table.timestamps();
        })
        .await
}
