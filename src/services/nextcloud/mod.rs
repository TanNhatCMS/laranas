//! Lớp API để client Nextcloud (app Android, desktop) kết nối LaraNAS:
//! `docs/spec-nextcloud-compat.md` (hợp đồng từng endpoint) và
//! `docs/ke-hoach-nextcloud-compat.md` (thiết kế, nhiệm vụ).

pub mod app_tokens;
pub mod dav;
pub mod errors;
pub mod login_flow;
pub mod ocs;

use sha2::{Digest, Sha256};

use crate::config::NextcloudConfig;

/// Phiên bản server báo cho client. Nextcloud Android 35 không ép phiên bản, nhưng
/// dưới 30 thì nó cảnh báo server cũ, và từ 32 nó không tự tạo thư mục cha khi `PUT`.
pub const SERVER_MAJOR: u32 = 31;
pub const SERVER_MINOR: u32 = 0;
pub const SERVER_MICRO: u32 = 0;
pub const SERVER_VERSION_STRING: &str = "31.0.0";
pub const SERVER_VERSION: &str = "31.0.0.5";

/// `oc:id` của một mục là 8 chữ số id theo sau bởi hậu số này; phần số là id
/// LaraNAS, hậu số phân biệt cài đặt khi client đối chiếu mục giữa các tài khoản.
pub const INSTANCE_ID: &str = "laranas";

/// Lớp tương thích có được bật không (`NEXTCLOUD_COMPAT`).
pub fn enabled() -> bool {
    NextcloudConfig::current().enabled
}

/// SHA-256 hex (64 ký tự) của `value`.
pub fn sha256_hex(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

/// Cắt `value` còn tối đa 255 ký tự — bề rộng cột `string` của schema builder.
pub fn truncate_255(value: &str) -> String {
    value.chars().take(255).collect()
}

/// Chuỗi ngẫu nhiên `len` ký tự `[A-Za-z0-9]`, dùng được trong URL và header Basic
/// mà không cần encode.
pub fn random_alphanumeric(len: usize) -> laravel::Result<String> {
    const ALPHABET: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut out = Vec::with_capacity(len);
    let mut buf = [0u8; 64];
    while out.len() < len {
        getrandom::fill(&mut buf).map_err(|_| laravel::Error::msg("Không tạo được giá trị ngẫu nhiên."))?;
        // 248 = 62 × 4: bỏ các giá trị từ 248 trở lên để mọi ký tự đều đồng xác suất.
        for byte in buf {
            if byte < 248 {
                out.push(ALPHABET[(byte % 62) as usize]);
                if out.len() == len {
                    break;
                }
            }
        }
    }
    Ok(String::from_utf8(out).expect("ASCII"))
}
