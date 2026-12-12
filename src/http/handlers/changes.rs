//! Nhat ky thay doi cho client dong bo (docs/ke-hoach-delta-sync.md, P3/P5).
use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::task;
use laravel::time::ToSpan;
use serde_json::json;

use crate::http::{respond, validate};
use crate::models::User;
use crate::services::changes::{Changes, MAX_CHANGES};
use crate::services::messages;

/// Thoi gian giu request toi da (giay); duoi `SERVER_IDLE_TIMEOUT` mac dinh 75.
pub const MAX_WAIT_SECONDS: i64 = 25;

/// POST /api/v1/changes — `{cursor?, limit?, wait?}`. Thay doi sau `cursor` ma
/// user doc duoc, tang dan theo id: `{changes, next_cursor, has_more}`. Client
/// luu `next_cursor` va goi lai; `has_more` = con dong, goi tiep ngay.
/// `wait` (giay, toi da 25) bien request thanh long-poll: chua co gi thi server
/// kiem lai moi giay toi het `wait` roi moi tra danh sach rong.
/// `cursor` cu hon moc da prune (P6) tra 410: client lay cursor moi va tai lai.
pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let cursor = validate::as_u64(&body, "cursor").unwrap_or(0);
    let limit = validate::as_i64(&body, "limit").unwrap_or(MAX_CHANGES);
    let wait = validate::as_i64(&body, "wait").unwrap_or(0).clamp(0, MAX_WAIT_SECONDS);
    if cursor < Changes::pruned_through().await? {
        return Ok(respond::fail(410, messages::changes_cursor_expired()));
    }
    let mut changes = Changes::since(&user, cursor, limit).await?;
    for _ in 0..wait {
        if !changes.is_empty() {
            break;
        }
        task::sleep(1.seconds()).await;
        changes = Changes::since(&user, cursor, limit).await?;
    }
    let has_more = changes.len() as i64 >= limit.clamp(1, MAX_CHANGES);
    let next_cursor = changes.last().map_or(cursor, |change| change.id);
    Ok(respond::ok(json!({
        "changes": changes,
        "next_cursor": next_cursor,
        "has_more": has_more,
    })))
}
