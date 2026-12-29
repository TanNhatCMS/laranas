//! Hoạt động của chính user cho client Nextcloud (docs/spec-nextcloud-compat.md NC-20).
//! Đối tượng Activity dựng theo model `Activity.kt` của app Android (android-library).

use laravel::auth::Authenticated;
use laravel::http::{Request, Response};
use serde_json::json;

use crate::models::User;
use crate::services::activity_log::{ActivityFilter, ActivityLogService};
use crate::services::nextcloud::errors::ocs;

/// Số hoạt động một trang trả cho client.
const DEFAULT_LIMIT: i64 = 50;

/// `GET /ocs/v2.php/apps/activity/api/v2/activity` (NC-20): nhật ký do chính user gây ra,
/// mới nhất trước; `limit` chặn số dòng, `since` = id của hoạt động cũ nhất lần trước
/// (pagination của client; header `X-Activity-Last-Given` trả id cũ nhất của trang này).
pub async fn activity(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let query = request.uri().query().unwrap_or_default();
    let param = |name: &str| {
        url::form_urlencoded::parse(query.as_bytes())
            .find(|(key, _)| key == name)
            .and_then(|(_, value)| value.parse::<i64>().ok())
    };
    let limit = param("limit").unwrap_or(DEFAULT_LIMIT).clamp(1, 200);
    let since = param("since");
    let filter = ActivityFilter {
        actor_id: Some(user.id),
        before_id: since,
        ..Default::default()
    };
    let page = ActivityLogService::query(&filter, 1, limit).await?;
    let activities: Vec<serde_json::Value> = page
        .entries
        .iter()
        .map(|entry| {
            let properties = entry.properties.clone().unwrap_or_default();
            let object_name = ["new_name", "name", "file_name"]
                .iter()
                .find_map(|key| properties.get(*key).and_then(|value| value.as_str()))
                .unwrap_or_default()
                .to_string();
            let subject_id = entry.subject_id.as_deref().and_then(|id| id.parse::<u64>().ok());
            json!({
                "activity_id": entry.id,
                "datetime": entry.created_at,
                "date": entry.created_at,
                "app": "laranas",
                "type": entry.action,
                "user": entry.causer_username,
                "affecteduser": user.username,
                "subject": format!("{} {}", entry.action, object_name).trim().to_string(),
                "message": "",
                "icon": "",
                "link": "",
                "object_type": entry.subject_type.clone().unwrap_or_default(),
                "object_id": subject_id.map(|id| id.to_string()).unwrap_or_default(),
                "object_name": object_name,
                "previews": [],
                "subject_rich": {
                    "type": "highlight",
                    "id": subject_id.unwrap_or(0).to_string(),
                    "name": entry.causer_name.clone().unwrap_or_default(),
                },
            })
        })
        .collect();
    let last_given = page
        .entries
        .last()
        .map(|entry| entry.id.to_string())
        .unwrap_or_default();
    // `ocs.data` là MẢNG các hoạt động (endpoint-v2), không bọc trong khóa khác.
    let mut response = ocs::ok(json!(activities));
    response = response.with_header("x-activity-last-given", last_given);
    Ok(response)
}
