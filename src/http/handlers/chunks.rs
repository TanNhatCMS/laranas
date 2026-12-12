use laravel::auth::Authenticated;
use laravel::http::Download;
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::file_commits::sync_error_response;
use crate::http::{respond, validate};
use crate::models::User;
use crate::services::messages;
use crate::services::sync_commits::SyncCommits;

/// Query string cua `PUT|POST /chunks`.
#[laravel::query]
pub struct ChunkQuery {
    pub hash: Option<String>,
}

/// PUT|POST /api/v1/chunks?hash=<sha256> — body la bytes tho cua chunk
/// (toi da 8 MiB). Chi nhan hash ma mot negotiation con han cua user dang
/// can; server tu tinh lai hash. Gui lai cung chunk la vo hai.
pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let query = request.query::<ChunkQuery>().await?;
    let Some(hash) = query.hash else {
        return Ok(respond::bad_request(messages::required("hash")));
    };
    let Some(content) = request.content().filter(|bytes| !bytes.is_empty()) else {
        return Ok(respond::bad_request(messages::required("Body")));
    };
    let size = content.len();
    match SyncCommits::receive(user.id, &hash, content.clone()).await {
        Ok(()) => Ok(respond::ok(json!({ "hash": hash, "size": size }))),
        Err(err) => sync_error_response(err),
    }
}

/// POST /api/v1/chunks/show — `{hash}`. Bytes cua chunk neu user doc duoc no
/// (thuoc mot file / phien ban trong folder co quyen `read`), khong thi 404.
pub async fn show(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let body = validate::body(&request).await;
    let Some(hash) = validate::as_str(&body, "hash") else {
        return Ok(respond::bad_request(messages::required("hash")));
    };
    match SyncCommits::read_chunk(&user, hash).await {
        Ok(bytes) => Ok(Download::new(format!("{hash}.bin"), bytes.to_vec()).into_response()),
        Err(err) => sync_error_response(err),
    }
}
