//! Comment tren file (Req 12.1, 12.2, 15.1). Can quyen `read` tren file.
use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::{respond, validate};
use crate::models::{File, User};
use crate::services::comments::{CommentError, CommentService, CommentView, MAX_BODY_CHARS, can_read_file};
use crate::services::messages;

/// Tim file chua xoa va kiem tra quyen doc; `Err(response)` khi phai dung.
async fn readable_file(user: &User, file_id: u64) -> laravel::Result<Result<File, Response>> {
    let Some(file) = File::find_alive(file_id).await? else {
        return Ok(Err(respond::not_found(messages::not_found("Tập tin"))));
    };
    if !can_read_file(user.id, &file).await? {
        return Ok(Err(respond::forbidden(messages::permission_denied())));
    }
    Ok(Ok(file))
}

fn comment_json(comment: &CommentView) -> Value {
    json!({
        "id": comment.id,
        "file_id": comment.file_id,
        "user": {
            "id": comment.user_id,
            "name": comment.author_name,
            "username": comment.author_username,
        },
        "body": comment.body,
        "created_at": comment.created_at,
        "mentions": comment.mentions.iter().map(|m| json!({
            "id": m.id,
            "username": m.username,
        })).collect::<Vec<_>>(),
    })
}

/// POST /api/v1/comments/create — `{file_id, body}` (Req 12.1, 12.2).
pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(file_id) = validate::as_u64(&body, "file_id") else {
        return Ok(respond::bad_request(messages::required("file_id")));
    };
    let Some(text) = validate::as_str(&body, "body") else {
        return Ok(respond::bad_request(messages::required("body")));
    };
    let file = match readable_file(&user, file_id).await? {
        Ok(file) => file,
        Err(response) => return Ok(response),
    };
    match CommentService::post(&user, &file, text).await {
        Ok(comment) => Ok(respond::ok_msg(
            "Đã đăng bình luận.",
            json!({ "comment": comment_json(&comment) }),
        )),
        Err(CommentError::EmptyBody) => Ok(respond::bad_request(messages::required("body"))),
        Err(CommentError::BodyTooLong) => Ok(respond::bad_request(messages::max("body", MAX_BODY_CHARS))),
        Err(CommentError::Db(err)) => Err(err),
    }
}

/// POST /api/v1/comments — `{file_id}`; comment cu nhat truoc (Req 12.1).
pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(file_id) = validate::as_u64(&body, "file_id") else {
        return Ok(respond::bad_request(messages::required("file_id")));
    };
    let file = match readable_file(&user, file_id).await? {
        Ok(file) => file,
        Err(response) => return Ok(response),
    };
    let comments = CommentService::list(file.id).await?;
    let items: Vec<Value> = comments.iter().map(comment_json).collect();
    Ok(respond::ok(json!({ "comments": items })))
}
