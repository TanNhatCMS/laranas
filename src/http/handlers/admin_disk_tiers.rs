//! Tang luu tru cua mot disk (docs/ke-hoach-delta-sync.md, P6).
use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::json;

use super::admin_disks::disk_error;
use crate::http::{respond, validate};
use crate::models::User;
use crate::services::disk_registry::{DiskRegistry, disk_to_json};
use crate::services::messages;

/// POST /api/v1/admin/disks/tier — `{disk_id, tier: "hot"|"cold"}`. Chunk cu,
/// lau khong doc duoc `ChunkTierJob` chuyen sang disk `cold`.
pub async fn update(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(disk_id) = validate::as_u64(&body, "disk_id") else {
        return Ok(respond::bad_request(messages::required("disk_id")));
    };
    let Some(tier) = validate::as_str(&body, "tier") else {
        return Ok(respond::bad_request(messages::required("tier")));
    };
    match DiskRegistry::set_tier(Some(admin.id), disk_id, tier).await {
        Ok(disk) => Ok(respond::ok(json!({ "disk": disk_to_json(&disk, true) }))),
        Err(err) => disk_error(err),
    }
}
