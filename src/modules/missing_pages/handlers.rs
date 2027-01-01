use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::StatusCode;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use spatie_missing_page_redirector::RedirectRule;
use url::Url;

use super::MissingPagesConfig;
use crate::http::{respond, validate};
use crate::models::User;
use crate::services::messages;
use crate::services::system_permissions::{self, REDIRECTS_MANAGE, REDIRECTS_VIEW};

pub async fn admin_rules(Authenticated(user): Authenticated<User>) -> respond::ApiResult {
    if !system_permissions::allows(user.id, REDIRECTS_VIEW).await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    let rows = db::query!("SELECT id, source, target, status FROM redirect_rules ORDER BY id")
        .select()
        .await?;
    let mut rules = Vec::with_capacity(rows.len());
    for row in rows {
        rules.push(json!({
            "id": row.try_get::<u64>("id")?,
            "from": row.try_get::<String>("source")?,
            "to": row.try_get::<String>("target")?,
            "status": row.try_get::<i32>("status")?,
        }));
    }
    Ok(respond::ok(json!({ "rules": rules })))
}

fn input(body: &Value) -> Result<(&str, &str, i32), &'static str> {
    let from = validate::as_str(body, "from")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("Hãy nhập đường dẫn cũ.")?;
    let to = validate::as_str(body, "to")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("Hãy nhập đường dẫn mới.")?;
    let status = validate::as_i64(body, "status")
        .filter(|s| matches!(s, 301 | 302 | 303 | 307 | 308))
        .ok_or("Mã chuyển hướng không hợp lệ.")? as i32;
    if from.len() > 255
        || to.len() > 2048
        || !from.is_ascii()
        || from.bytes().any(|byte| byte <= b' ' || byte == 127)
        || from == "/api"
        || from.starts_with("/api/")
        || to.starts_with("//")
        || from == to
    {
        return Err("Đường dẫn không hợp lệ; hãy dùng đường dẫn khác nhau.");
    }
    let code = StatusCode::from_u16(status as u16).map_err(|_| "Mã chuyển hướng không hợp lệ.")?;
    RedirectRule::new(from, to)
        .and_then(|rule| rule.status(code))
        .map_err(|_| "Quy tắc chuyển hướng không hợp lệ.")?;
    if !to.starts_with('/') {
        let target = Url::parse(to).map_err(|_| "Địa chỉ đích không hợp lệ.")?;
        let config = laravel::config();
        let allowed = config.get::<MissingPagesConfig>().is_some_and(|settings| {
            std::iter::once(settings.app_url.as_str())
                .chain(settings.origins())
                .filter_map(|origin| Url::parse(origin).ok())
                .any(|origin| origin.origin() == target.origin())
        });
        if !allowed {
            return Err("Tên miền đích chưa được cấu hình cho phép.");
        }
    }
    Ok((from, to, status))
}

pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    if !system_permissions::allows(user.id, REDIRECTS_MANAGE).await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    let body = validate::body(&request).await;
    let (source, target, status) = match input(&body) {
        Ok(value) => value,
        Err(error) => return Ok(respond::bad_request(error)),
    };
    let now: Timestamp = laravel::now().into();
    let id = match db::query!(
        "INSERT INTO redirect_rules (source, target, status, created_at, updated_at) VALUES ({source}, {target}, {status}, {now}, {now}) RETURNING id"
    ).insert_returning_id().await {
        Ok(Some(id)) => id,
        Ok(None) => return Err(laravel::Error::msg("redirect rule insert returned no id")),
        Err(error) if db::is_unique_violation(&error) => return Ok(respond::bad_request("Đường dẫn cũ đã có quy tắc.")),
        Err(error) => return Err(error),
    };
    Ok(respond::ok(json!({ "id": id })))
}

pub async fn update(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    if !system_permissions::allows(user.id, REDIRECTS_MANAGE).await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    let body = validate::body(&request).await;
    let Some(id) = validate::as_u64(&body, "id") else {
        return Ok(respond::bad_request("Thiếu ID quy tắc."));
    };
    let (source, target, status) = match input(&body) {
        Ok(value) => value,
        Err(error) => return Ok(respond::bad_request(error)),
    };
    let now: Timestamp = laravel::now().into();
    let changed = match db::query!(
        "UPDATE redirect_rules SET source = {source}, target = {target}, status = {status}, updated_at = {now} WHERE id = {id}"
    ).update().await {
        Ok(changed) => changed,
        Err(error) if db::is_unique_violation(&error) => return Ok(respond::bad_request("Đường dẫn cũ đã có quy tắc.")),
        Err(error) => return Err(error),
    };
    if changed == 0 {
        return Ok(respond::not_found("Không tìm thấy quy tắc."));
    }
    Ok(respond::ok(json!({ "id": id })))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    if !system_permissions::allows(user.id, REDIRECTS_MANAGE).await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    let body = validate::body(&request).await;
    let Some(id) = validate::as_u64(&body, "id") else {
        return Ok(respond::bad_request("Thiếu ID quy tắc."));
    };
    if db::query!("DELETE FROM redirect_rules WHERE id = {id}")
        .delete()
        .await?
        == 0
    {
        return Ok(respond::not_found("Không tìm thấy quy tắc."));
    }
    Ok(respond::ok(json!({ "id": id })))
}
