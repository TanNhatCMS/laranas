use laravel::auth::Authenticated;
use laravel::http::{Request, Response, StatusCode};
use laravel::prelude::*;
use serde_json::json;

use crate::models::User;
use crate::services::nextcloud::{errors::ocs, ocs as payload};

/// `GET /ocs/v2.php/cloud/user` (NC-3).
pub async fn user(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    Ok(ocs::ok(payload::user(&user).await?))
}

/// `GET /ocs/v2.php/cloud/capabilities` (NC-4). Client gửi lại `If-None-Match` bằng etag nó
/// đang giữ; trả 304 để nó dùng bản đã cache.
pub async fn capabilities(request: Request) -> Response {
    let body = serde_json::to_string(&ocs::envelope(payload::capabilities())).unwrap_or_default();
    let etag = format!("\"{}\"", &crate::services::nextcloud::sha256_hex(&body)[..32]);
    if request.header("if-none-match").is_some_and(|value| value == etag) {
        return "".with_status(StatusCode::NOT_MODIFIED).with_header("etag", etag);
    }
    body.with_header("content-type", "application/json; charset=utf-8")
        .with_header("etag", etag)
}

/// `GET /ocs/v2.php/apps/notifications/api/v2/notifications` (NC-18): chưa có thông báo
/// đẩy nào cho client, trả danh sách rỗng.
pub async fn notifications() -> Response {
    ocs::ok(json!([]))
}

/// `GET /ocs/v2.php/apps/user_status/api/v1/statuses/{user}` (NC-19): LaraNAS không có
/// trạng thái người dùng; client chỉ cần biết là không có gì để hiện.
pub async fn user_status() -> Response {
    ocs::ok(json!(null))
}

/// `GET …/api/v1/predefined_statuses` (NC-19): không có bộ trạng thái định sẵn.
pub async fn predefined_statuses() -> Response {
    ocs::ok(json!([]))
}

/// `GET /ocs/v2.php/apps/recommendations/api/v1/recommendations` (NC-21): chưa có gợi ý.
pub async fn recommendations() -> Response {
    ocs::ok(json!([]))
}
