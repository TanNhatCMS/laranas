use serde_json::{Value, json};

use super::{SERVER_MAJOR, SERVER_MICRO, SERVER_MINOR, SERVER_VERSION_STRING};
use crate::models::User;
use crate::services::quota::QuotaService;

/// Cỡ mảnh client dùng khi tải lên chia mảnh kiểu cũ (`files.chunked_upload.max_size`):
/// 15 MiB = 3 phần 5 MiB của `UploadSessionService`, nên một mảnh luôn nhỏ hơn giới hạn body.
pub const CHUNKED_UPLOAD_MAX_SIZE: i64 = 15 * 1024 * 1024;

/// Nextcloud báo `-3` khi tài khoản không có hạn mức; client chỉ hiện `used` khi thấy giá trị này.
pub const SPACE_UNLIMITED: i64 = -3;

/// `GET /ocs/v2.php/cloud/capabilities` (docs/spec-nextcloud-compat.md NC-4). Chỉ liệt kê
/// những thứ LaraNAS thật sự có: parser của client yêu cầu đủ leaf của một nhánh đã có mặt,
/// và một capability quảng bá sai sẽ làm client gọi endpoint không tồn tại.
pub fn capabilities() -> Value {
    let name = laravel::config().app.name.clone();
    json!({
        "version": {
            "major": SERVER_MAJOR,
            "minor": SERVER_MINOR,
            "micro": SERVER_MICRO,
            "string": SERVER_VERSION_STRING,
            "edition": "",
            "extendedSupport": false,
        },
        "capabilities": {
            "core": {
                "pollinterval": 60,
                "webdav-root": "remote.php/webdav",
                "reference-api": false,
                "mod-rewrite-working": false,
            },
            "dav": { "chunking": "1.0" },
            "files": {
                "bigfilechunking": true,
                "chunked_upload": { "max_size": CHUNKED_UPLOAD_MAX_SIZE, "max_parallel_count": 3 },
                "undelete": true,
                "versioning": true,
            },
            "activity": { "apiv2": ["filters", "filters_tags", "endpoint_v4"] },
            "files_sharing": {
                "api_enabled": true,
                "public": { "enabled": true },
                "resharing": false,
                "user": { "send_mail": false },
                "federation": { "outgoing": false, "incoming": false },
            },
            "theming": {
                "name": name,
                "slogan": "",
                "color": "#2563eb",
                "color-text": "#ffffff",
                "color-element": "#2563eb",
                "background-default": true,
                "background-plain": false,
            },
            "notifications": {
                "ocs-endpoints": ["list", "get", "delete", "clear", "icon", "rich-strings"],
            },
        }
    })
}

/// `GET /ocs/v2.php/cloud/user` (NC-3). `quota.quota` không được bằng 0: client coi đó là lỗi.
pub async fn user(user: &User) -> laravel::Result<Value> {
    let usage = QuotaService::usage(user.id).await?;
    let quota = if usage.quota_bytes > 0 {
        let used = usage.used_bytes;
        let total = usage.quota_bytes;
        let relative = ((used as f64 / total as f64) * 10_000.0).round() / 100.0;
        json!({
            "free": (total - used).max(0),
            "used": used,
            "total": total,
            "relative": relative,
            "quota": total,
        })
    } else {
        json!({ "free": SPACE_UNLIMITED, "used": usage.used_bytes, "total": SPACE_UNLIMITED, "relative": 0.0, "quota": SPACE_UNLIMITED })
    };
    Ok(json!({
        "id": user.username,
        "enabled": !user.is_disabled(),
        "display-name": user.name,
        "displayname": user.name,
        "phone": "",
        "address": "",
        "website": "",
        "twitter": "",
        "groups": [],
        "language": "vi",
        "locale": "vi",
        "quota": quota,
    }))
}
