//! In-app notifications of the signed-in user (`src/notifications.rs`).
use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::{respond, validate};
use crate::models::User;
use crate::notifications::{Inbox, MARK_READ_MAX_IDS};
use crate::services::messages;

const PAGE_SIZE: i64 = 20;

/// POST /api/v1/notifications — `{unread, items}` of the caller only.
pub async fn index(Authenticated(user): Authenticated<User>) -> respond::ApiResult {
    Ok(respond::ok(Inbox::summary(user.id, PAGE_SIZE).await?))
}

/// POST /api/v1/notifications/read — body `{ids?: [u64]}`; without `ids`, marks every notification read.
pub async fn update(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let ids = match body.get("ids") {
        None | Some(Value::Null) => None,
        Some(Value::Array(values)) if values.len() <= MARK_READ_MAX_IDS => {
            let parsed: Option<Vec<u64>> = values.iter().map(Value::as_u64).collect();
            match parsed {
                Some(ids) => Some(ids),
                None => return Ok(respond::fail(400, messages::notification_ids_invalid())),
            }
        }
        Some(_) => return Ok(respond::fail(400, messages::notification_ids_invalid())),
    };
    let changed = Inbox::mark_read(user.id, ids.as_deref()).await?;
    Ok(respond::ok(json!({ "changed": changed })))
}
