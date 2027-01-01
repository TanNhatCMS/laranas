//! Feed hoat dong cua muc va audit log cua admin (Req 12.4-12.6).
use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::http::{respond, validate};
use crate::models::User;
use crate::services::activity_log::{ActivityFilter, ActivityLogService, ActivityPage, DEFAULT_PER_PAGE, FeedAccess};
use crate::services::messages;
use crate::services::share_links::ShareableKind;
use crate::services::system_permissions;

fn page_json(page: &ActivityPage) -> Value {
    json!({
        "activities": page.entries.iter().map(|e| e.to_json()).collect::<Vec<_>>(),
        "page": page.page,
        "per_page": page.per_page,
        "has_more": page.has_more,
    })
}

/// So giay epoch hoac chuoi RFC 3339; thieu / `null` = `Ok(None)`.
fn parse_time(body: &Value, field: &str) -> Result<Option<Timestamp>, ()> {
    match body.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => {
            let secs = n.as_i64().ok_or(())?;
            Timestamp::from_second(secs).map(Some).map_err(|_| ())
        }
        Some(Value::String(s)) => s.parse::<Timestamp>().map(Some).map_err(|_| ()),
        Some(_) => Err(()),
    }
}

fn paging(body: &Value) -> (i64, i64) {
    (
        validate::as_i64(body, "page").unwrap_or(1),
        validate::as_i64(body, "per_page").unwrap_or(DEFAULT_PER_PAGE),
    )
}

/// POST /api/v1/activity — `{subject_type: "file"|"folder", subject_id, page?, per_page?}`.
/// Moi nhat truoc. 404 khi muc khong ton tai, 403 khi khong co quyen `read`.
/// 200: `{success, data:{activities:[{id, action, subject_type, subject_model,
/// subject_id, causer:{id,name,username}|null, properties, created_at}],
/// page, per_page, has_more}}`.
pub async fn feed(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(kind) = validate::as_str(&body, "subject_type").and_then(ShareableKind::parse) else {
        return Ok(respond::bad_request(messages::required("subject_type")));
    };
    let Some(subject_id) = validate::as_u64(&body, "subject_id") else {
        return Ok(respond::bad_request(messages::required("subject_id")));
    };
    match ActivityLogService::can_view_feed(&user, kind, subject_id).await? {
        FeedAccess::NotFound => return Ok(respond::not_found(messages::not_found("Mục"))),
        FeedAccess::Forbidden => return Ok(respond::forbidden(messages::permission_denied())),
        FeedAccess::Allowed => {}
    }
    let (page, per_page) = paging(&body);
    let result = ActivityLogService::feed(kind, subject_id, page, per_page).await?;
    Ok(respond::ok(page_json(&result)))
}

/// POST /api/v1/admin/audit-log — can quyen `audit.view` (403 voi nguoi khac). Bo loc tuy
/// chon: `actor_id`, `action`, `subject_type` (`file`|`folder`), `subject_id`
/// (can `subject_type`), `from`, `to` (epoch giay hoac RFC 3339, bao gom hai
/// dau), `page`, `per_page`. Tra cung dang voi `feed`, them `ip` cua cac hanh dong doi quyen.
pub async fn audit_log(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    // Nhom `/admin` da co `require_admin`; kiem tra lai de handler khong phu
    // thuoc cach dang ky route.
    if !system_permissions::allows(user.id, system_permissions::AUDIT_VIEW).await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    let body = validate::body(&request).await;
    let mut filter = ActivityFilter::default();
    if body.get("actor_id").is_some_and(|v| !v.is_null()) {
        let Some(actor) = validate::as_u64(&body, "actor_id") else {
            return Ok(respond::bad_request(messages::regex("actor_id")));
        };
        filter.actor_id = Some(actor);
    }
    if let Some(action) = validate::as_str(&body, "action").filter(|a| !a.is_empty()) {
        filter.action = Some(action.to_string());
    }
    if body.get("subject_type").is_some_and(|v| !v.is_null()) {
        let Some(kind) = validate::as_str(&body, "subject_type").and_then(ShareableKind::parse) else {
            return Ok(respond::bad_request(messages::in_list("subject_type")));
        };
        match validate::as_u64(&body, "subject_id") {
            Some(id) => filter.subject = Some((kind, id)),
            None => filter.subject_kind = Some(kind),
        }
    } else if body.get("subject_id").is_some_and(|v| !v.is_null()) {
        return Ok(respond::bad_request(messages::required("subject_type")));
    }
    let (Ok(from), Ok(to)) = (parse_time(&body, "from"), parse_time(&body, "to")) else {
        return Ok(respond::bad_request(messages::regex("from, to")));
    };
    filter.from = from;
    filter.to = to;
    let (page, per_page) = paging(&body);
    let result = ActivityLogService::query(&filter, page, per_page).await?;
    let mut data = page_json(&result);
    data["activities"] = result.entries.iter().map(|entry| entry.to_audit_json()).collect();
    Ok(respond::ok(data))
}
