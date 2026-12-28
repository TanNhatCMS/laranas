use laravel::db::Transaction;

// App password của client Nextcloud (docs/spec-nextcloud-compat.md §3.1). Client gửi
// `Authorization: Basic loginName:appPassword` trên mọi request và không có luồng làm mới,
// nên token dài hạn và chỉ lưu SHA-256 (`token_hash`). `revoked_at` NULL = còn hiệu lực.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("app_tokens", |table| {
            table.id();
            table.foreign_id("user_id").references("users").cascade_on_delete();
            table.string("token_hash").length(64).unique();
            table.string("login_name");
            table.string("name");
            table.timestamp("last_used_at").nullable();
            table.timestamp("revoked_at").nullable();
            table.timestamps();
            table.index(["user_id"]);
        })
        .await
}
