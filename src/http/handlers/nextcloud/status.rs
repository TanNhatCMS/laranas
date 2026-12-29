use laravel::http::{Response, StatusCode};
use laravel::prelude::*;
use serde_json::json;

use crate::services::nextcloud::{SERVER_MAJOR, SERVER_MICRO, SERVER_MINOR, SERVER_VERSION, SERVER_VERSION_STRING};

/// `GET /status.php` (docs/spec-nextcloud-compat.md NC-1): client gọi ẩn danh trước khi đăng
/// nhập và sau mỗi lần đồng bộ. `installed: false` hay `maintenance: true` sẽ làm client dừng,
/// nên chỉ phản ánh trạng thái tĩnh của bản dựng.
pub async fn status() -> Response {
    Json(json!({
        "installed": true,
        "maintenance": false,
        "needsDbUpgrade": false,
        "version": SERVER_VERSION,
        "versionstring": SERVER_VERSION_STRING,
        "major": SERVER_MAJOR,
        "minor": SERVER_MINOR,
        "micro": SERVER_MICRO,
        "edition": "",
        "productname": laravel::config().app.name,
        "extendedSupport": false,
    }))
    .with_header("access-control-allow-origin", "*")
    .into_response()
}

/// Phản hồi rỗng mang mã trạng thái (DAV dùng nhiều: 201, 204, 404…).
pub fn status_only(status: StatusCode) -> Response {
    "".with_status(status)
}
