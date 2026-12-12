//! Nhat ky thay doi cho client dong bo (docs/ke-hoach-delta-sync.md, P3).
use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::json;

use crate::http::{respond, validate};
use crate::models::User;
use crate::services::changes::{Changes, MAX_CHANGES};

/// POST /api/v1/changes — `{cursor?, limit?}`. Thay doi sau `cursor` ma user
/// doc duoc, tang dan theo id: `{changes, next_cursor, has_more}`. Client
/// luu `next_cursor` va goi lai; `has_more` = con dong, goi tiep ngay.
pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let cursor = validate::as_u64(&body, "cursor").unwrap_or(0);
    let limit = validate::as_i64(&body, "limit").unwrap_or(MAX_CHANGES);
    let changes = Changes::since(&user, cursor, limit).await?;
    let has_more = changes.len() as i64 >= limit.clamp(1, MAX_CHANGES);
    let next_cursor = changes.last().map_or(cursor, |change| change.id);
    Ok(respond::ok(json!({
        "changes": changes,
        "next_cursor": next_cursor,
        "has_more": has_more,
    })))
}
