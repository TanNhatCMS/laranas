use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::common::check_folder_permission;
use crate::http::handlers::file_commits::sync_error_response;
use crate::http::{respond, validate};
use crate::models::User;
use crate::services::messages;
use crate::services::sync_commits::{ChunkRef, NegotiationInput, SyncCommits};

/// POST /api/v1/chunk-negotiations — `{folder_id, file_id?, name, size,
/// checksum_sha256?, base_version?, chunks:[{hash, size}]}` (toi da 64 MiB). Tra
/// `{negotiation_id, missing:[hash], expires_at}`: client chi gui bytes cua
/// cac hash trong `missing` (`PUT /api/v1/chunks?hash=`) roi goi
/// `POST /api/v1/file-commits`.
pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(folder_id) = validate::as_u64(&body, "folder_id") else {
        return Ok(respond::bad_request(messages::required("folder_id")));
    };
    let Some(name) = validate::as_str(&body, "name").map(str::trim).filter(|n| !n.is_empty()) else {
        return Ok(respond::bad_request(messages::required("Name")));
    };
    let Some(size) = validate::as_i64(&body, "size").filter(|size| *size >= 0) else {
        return Ok(respond::bad_request(messages::required("size")));
    };
    let Some(items) = body.get("chunks").and_then(|chunks| chunks.as_array()) else {
        return Ok(respond::bad_request(messages::required("chunks")));
    };
    let mut chunks = Vec::with_capacity(items.len());
    for item in items {
        let (Some(hash), Some(chunk_size)) = (validate::as_str(item, "hash"), validate::as_i64(item, "size")) else {
            return Ok(respond::bad_request(messages::required("chunks[].hash, chunks[].size")));
        };
        chunks.push(ChunkRef {
            hash: hash.to_string(),
            size: chunk_size,
        });
    }
    let file_id = validate::as_u64(&body, "file_id");
    // Trung ten thi ghi de file do: can them quyen `update`, nhu upload thuong.
    let replaces = file_id.is_some() || SyncCommits::existing_named(folder_id, name).await?.is_some();
    let permission = if replaces { "update" } else { "create" };
    if let Some(err) = check_folder_permission(&user, folder_id, permission, false).await? {
        return Ok(err);
    }

    let input = NegotiationInput {
        folder_id,
        file_id,
        name: name.to_string(),
        size,
        checksum_sha256: validate::as_str(&body, "checksum_sha256").map(str::to_string),
        base_version: validate::as_i64(&body, "base_version"),
        chunks,
    };
    match SyncCommits::negotiate(&user, input).await {
        Ok((negotiation, missing)) => Ok(respond::ok(json!({
            "negotiation_id": negotiation.id,
            "missing": missing,
            "expires_at": negotiation.expires_at,
        }))),
        Err(err) => sync_error_response(err),
    }
}
