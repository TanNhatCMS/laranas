use laravel::console::{Console, command};

use crate::jobs::run_access_expiry;

/// Chạy ngay `AccessExpiryJob`: gỡ hẳn các quyền đã hết hạn.
/// Chạy: `cargo run -- laranas:access:expire`.
#[command("laranas:access:expire")]
async fn expire(console: &mut Console) {
    match run_access_expiry().await {
        Ok((users, grants)) => console.info(format!(
            "Đã gỡ quyền hệ thống hết hạn của {users} người và {grants} lượt chia sẻ hết hạn."
        )),
        Err(error) => console.error(format!("Không gỡ được quyền hết hạn: {error}")),
    }
}
