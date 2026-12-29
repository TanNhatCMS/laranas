use laravel::auth::Authenticated;
use laravel::http::{Request, Response, StatusCode};
use laravel::prelude::*;
use serde_json::json;

use crate::models::User;
use crate::notifications::Inbox;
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

/// Số thông báo một trang trả cho client.
const NOTIFICATIONS_PAGE: i64 = 50;

/// Đối tượng notification của Nextcloud dựng từ một hàng inbox của LaraNAS.
fn nextcloud_notification(user: &User, item: &serde_json::Value) -> serde_json::Value {
    json!({
        "notification_id": item["id"],
        "app": "laranas",
        "user": user.username,
        "datetime": item["created_at"],
        "object_type": "app",
        "object_id": item["id"],
        "subject": item["title"],
        "message": item["body"],
        "link": item["url"],
        "actions": [],
        "icon": "",
    })
}

/// `GET /ocs/v2.php/apps/notifications/api/v2/notifications` (NC-18): inbox của user,
/// mới nhất trước.
pub async fn notifications(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let inbox = Inbox::summary(user.id, NOTIFICATIONS_PAGE).await?;
    let items = inbox["items"].as_array().cloned().unwrap_or_default();
    Ok(ocs::ok(json!(
        items
            .iter()
            .map(|item| nextcloud_notification(&user, item))
            .collect::<Vec<_>>()
    )))
}

/// `GET …/notifications/{id}` (NC-18): một thông báo; của người khác hoặc không có → 404.
pub async fn notification(Authenticated(user): Authenticated<User>, id: Params<u64>) -> laravel::Result<Response> {
    match Inbox::find(user.id, id.0).await? {
        Some(item) => Ok(ocs::ok(nextcloud_notification(&user, &item))),
        None => Ok(ocs::failure(404, "Không tìm thấy thông báo.")),
    }
}

/// `DELETE …/notifications/{id}` (NC-18): đánh dấu đã đọc (đóng thông báo).
pub async fn dismiss(Authenticated(user): Authenticated<User>, id: Params<u64>) -> laravel::Result<Response> {
    Inbox::mark_read(user.id, Some(&[id.0])).await?;
    Ok(ocs::ok(json!([])))
}

/// `DELETE …/notifications` (NC-18): đánh dấu tất cả đã đọc.
pub async fn clear(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let changed = Inbox::mark_read(user.id, None).await?;
    Ok(ocs::ok(json!({ "changed": changed })))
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
