use laravel::db::Transaction;

// Luồng đăng nhập Login Flow v2 (docs/spec-nextcloud-compat.md §3.2). Hai token chỉ lưu
// SHA-256. `status`: `pending` | `granted` | `declined` | `consumed`. App password được sinh
// ở bước poll nên bảng này không bao giờ giữ giá trị thô.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("login_flow_tokens", |table| {
            table.id();
            table.string("poll_token_hash").length(64).unique();
            table.string("login_token_hash").length(64).unique();
            table.string("client_name");
            table.string("client_ip").nullable();
            table.string("status");
            table
                .foreign_id("user_id")
                .nullable()
                .references("users")
                .null_on_delete();
            table.timestamps();
            table.index(["status", "created_at"]);
        })
        .await
}
