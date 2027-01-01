use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::common::{check_file_permission, check_folder_permission};
use crate::http::handlers::file_commits::sync_error_response;
use crate::http::handlers::uploads::upload_target;
use crate::http::{respond, validate};
use crate::models::{File, User};
use crate::services::messages;
use crate::services::sync_commits::{ChunkRef, NegotiationInput, SyncCommits, validate_manifest};

/// POST /api/v1/chunk-negotiations — `{folder_id, file_id?, name, relative_path?,
/// size, checksum_sha256?, base_version?, chunks:[{hash, size}]}`. `relative_path`
/// tao thu muc con nhu `upload/init` (`name` co the bo qua). Ghi de file co san
/// toi da 64 MiB; file rong gui `chunks: []`. Tra
/// `{negotiation_id, missing:[hash], expires_at}`: client chi gui bytes cua
/// cac hash trong `missing` (`PUT /api/v1/chunks?hash=`) roi goi
/// `POST /api/v1/file-commits`.
pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(folder_id) = validate::as_u64(&body, "folder_id") else {
        return Ok(respond::bad_request(messages::required("folder_id")));
    };
    let given_name = validate::as_str(&body, "name").map(str::trim).filter(|n| !n.is_empty());
    let relative_path = validate::as_str(&body, "relative_path").filter(|p| !p.is_empty());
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
    let checksum = validate::as_str(&body, "checksum_sha256").map(str::to_string);
    // Kiem truoc khi `relative_path` tao thu muc.
    if let Err(message) = validate_manifest(size, checksum.as_deref(), &chunks) {
        return Ok(respond::bad_request(message));
    }
    let file_id = validate::as_u64(&body, "file_id");
    if file_id.is_some() && relative_path.is_some() {
        return Ok(respond::bad_request(messages::regex("relative_path")));
    }
    let (folder_id, name) = match upload_target(&user, folder_id, given_name, relative_path, "name").await? {
        Ok(target) => target,
        Err(response) => return Ok(response),
    };
    let name = name.as_str();
    // Trung ten thi ghi de file do: can them quyen `update`, nhu upload thuong.
    let replaces = file_id.is_some() || SyncCommits::existing_named(folder_id, name).await?.is_some();
    let permission = if replaces { "update" } else { "create" };
    // `file_id` phai thuoc `folder_id` (`negotiate` kiem); quyen sua co the den tu chinh file.
    let shared = match file_id {
        Some(id) => File::find_alive(id).await?.filter(|file| file.folder_id == folder_id),
        None => None,
    };
    let denied = match &shared {
        Some(file) => check_file_permission(&user, file, "update").await?,
        None => check_folder_permission(&user, folder_id, permission, false).await?,
    };
    if let Some(err) = denied {
        return Ok(err);
    }

    let input = NegotiationInput {
        folder_id,
        file_id,
        name: name.to_string(),
        size,
        checksum_sha256: checksum,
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
