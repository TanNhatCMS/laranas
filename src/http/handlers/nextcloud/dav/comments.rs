//! Bình luận của một file qua WebDAV (docs/spec-nextcloud-compat.md NC-17):
//! `/remote.php/dav/comments/files/{fileId}` — PROPFIND liệt kê, POST tạo, DELETE xóa
//! (`{fileId}/{commentId}`), PROPPATCH `oc:readMarker` đánh dấu đã đọc.

use laravel::http::{Method, Request, Response, StatusCode};
use laravel::prelude::*;

use crate::models::{File, User};
use crate::services::comments::{CommentError, CommentService, CommentView, can_read_file};
use crate::services::nextcloud::dav::files::multistatus_response;
use crate::services::nextcloud::dav::paths;
use crate::services::nextcloud::dav::xml::{self, DavResponse, NS_DAV, NS_OC, PropName, PropValue, multistatus};
use crate::services::nextcloud::errors::CompatError;

/// Xử lý `comments/files/{fileId}[/{commentId}]`. File không đọc được → 404 như mọi mục ẩn.
pub async fn handle(
    user: &User,
    file_id_segment: &str,
    rest: &[String],
    method: &Method,
    request: &Request,
) -> laravel::Result<Response> {
    let Ok(file_id) = file_id_segment.parse::<u64>() else {
        return Err(paths::not_found().into());
    };
    let Some(file) = File::find_alive(file_id).await? else {
        return Err(paths::not_found().into());
    };
    if !can_read_file(user.id, &file).await? {
        return Err(paths::not_found().into());
    }
    let base = format!("{}/remote.php/dav/comments/files/{file_id}", request.origin());
    match method.as_str() {
        "PROPFIND" => propfind(file_id, &base, rest).await,
        "POST" => store(user, &file, &base, request).await,
        "DELETE" => destroy(user, rest).await,
        "PROPPATCH" => mark_read(user, &file, &base, rest, request).await,
        _ => Err(CompatError::MethodNotAllowed.into()),
    }
}

fn prop(prefix: &str, name: &str) -> PropName {
    PropName {
        ns: if prefix == "oc" { NS_OC } else { NS_DAV }.to_string(),
        name: name.to_string(),
    }
}

/// Một bình luận thành `<d:response>`: href `…/{fileId}/{commentId}` + property `oc:` của
/// plugin comments Nextcloud.
fn comment_response(base: &str, comment: &CommentView) -> DavResponse {
    let text = |name: &str, value: String| (prop("oc", name), PropValue::Text(value));
    DavResponse {
        href: format!("{base}/{}", comment.id),
        found: vec![
            text("id", comment.id.to_string()),
            text("message", comment.body.clone()),
            text("actorId", comment.author_username.clone()),
            text("actorDisplayName", comment.author_name.clone()),
            text("actorType", "users".to_string()),
            text(
                "creationDateTime",
                comment.created_at.strftime("%Y-%m-%dT%H:%M:%SZ").to_string(),
            ),
            text("verb", "comment".to_string()),
        ],
        missing: Vec::new(),
    }
}

/// `PROPFIND`: cả collection (và các bình luận khi depth ≠ 0) hoặc một bình luận theo id.
async fn propfind(file_id: u64, base: &str, rest: &[String]) -> laravel::Result<Response> {
    let comments = CommentService::list(file_id).await?;
    if let Some(comment_id) = rest.first() {
        let Some(comment) = comments.iter().find(|comment| comment.id.to_string() == *comment_id) else {
            return Err(paths::not_found().into());
        };
        return Ok(multistatus_response(multistatus(&[comment_response(base, comment)])));
    }
    let mut responses = vec![DavResponse {
        href: format!("{base}/"),
        found: vec![(prop("dav", "resourcetype"), PropValue::Collection)],
        missing: Vec::new(),
    }];
    responses.extend(comments.iter().map(|comment| comment_response(base, comment)));
    Ok(multistatus_response(multistatus(&responses)))
}

/// `POST` body JSON `{actorId, actorType, verb, message}` (app Android) → 201 + `Location`.
async fn store(user: &User, file: &File, base: &str, request: &Request) -> laravel::Result<Response> {
    let body: serde_json::Value = serde_json::from_slice(request.content().map_or(&[], |bytes| bytes.as_ref()))
        .map_err(|_| CompatError::BadRequest("Body JSON không hợp lệ.".to_string()))?;
    let Some(message) = body.get("message").and_then(|value| value.as_str()) else {
        return Err(CompatError::BadRequest("Thiếu trường message.".to_string()).into());
    };
    match CommentService::post(user, file, message).await {
        Ok(comment) => Ok(""
            .with_status(StatusCode::CREATED)
            .with_header("location", format!("{base}/{}", comment.id))),
        Err(CommentError::EmptyBody) => Err(CompatError::BadRequest("Bình luận rỗng.".to_string()).into()),
        Err(CommentError::BodyTooLong) => Err(CompatError::BadRequest("Bình luận quá dài.".to_string()).into()),
        Err(CommentError::Db(err)) => Err(err),
    }
}

/// `DELETE …/{commentId}`: tác giả hoặc admin toàn cục; còn lại 404 (không lộ sự tồn tại).
async fn destroy(user: &User, rest: &[String]) -> laravel::Result<Response> {
    let Some(comment_id) = rest.first().and_then(|id| id.parse::<u64>().ok()) else {
        return Err(paths::not_found().into());
    };
    let is_admin = user.has_role("admin").await?;
    let deleted = CommentService::delete(user, comment_id, is_admin)
        .await
        .map_err(|err| match err {
            CommentError::Db(err) => err,
            _ => laravel::Error::msg("không xóa được bình luận"),
        })?;
    if !deleted {
        return Err(paths::not_found().into());
    }
    Ok("".with_status(StatusCode::NO_CONTENT))
}

/// `PROPPATCH oc:readMarker`: đánh dấu đã đọc hết bình luận tới hiện tại.
async fn mark_read(
    user: &User,
    file: &File,
    base: &str,
    rest: &[String],
    request: &Request,
) -> laravel::Result<Response> {
    let patch = xml::parse_proppatch(request.content().map_or(&[], |bytes| bytes.as_ref()))?;
    let mut response = DavResponse {
        href: if rest.is_empty() {
            format!("{base}/")
        } else {
            format!("{base}/{}", rest.join("/"))
        },
        ..Default::default()
    };
    let mut marked = false;
    for (prop, _) in patch.set {
        if prop.ns == NS_OC && prop.name == "readMarker" {
            marked = true;
            response.found.push((prop, PropValue::Empty));
        } else {
            response.missing.push(prop);
        }
    }
    for prop in patch.remove {
        if prop.ns == NS_OC && prop.name == "readMarker" {
            marked = true;
            response.found.push((prop, PropValue::Empty));
        } else {
            response.missing.push(prop);
        }
    }
    if marked {
        CommentService::mark_read(user.id, file.id).await?;
    }
    Ok(multistatus_response(multistatus(&[response])))
}
