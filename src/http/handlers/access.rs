//! Chia sẻ thư mục và tệp cho từng người (`services::sharing`).

use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::handlers::share_links::{parse_expiry, parse_target};
use crate::http::{respond, validate};
use crate::models::User;
use crate::services::access_grants::{self, Member, Relation};
use crate::services::messages;
use crate::services::sharing::{self, Denied, Target};

/// Số người gợi ý tối đa khi tìm để chia sẻ.
const MAX_CANDIDATES: usize = 10;

fn denied(reason: &Denied) -> Response {
    respond::fail(reason.status(), reason.message())
}

/// Mục trong body mà người gọi được quản lý việc chia sẻ. Mục không đọc được cũng là 403, không lộ
/// rằng nó có tồn tại hay không.
async fn managed_target(user: &User, body: &Value) -> laravel::Result<Result<Target, Response>> {
    let Some((kind, id)) = parse_target(body) else {
        return Ok(Err(respond::bad_request(messages::required(
            "shareable_type, shareable_id",
        ))));
    };
    match Target::find(kind, id).await? {
        Some(target) if sharing::may_share(user, &target).await? => Ok(Ok(target)),
        Some(_) => Ok(Err(respond::forbidden(messages::permission_denied()))),
        None if user.has_role("admin").await? => Ok(Err(respond::not_found(messages::not_found("mục chia sẻ")))),
        None => Ok(Err(respond::forbidden(messages::permission_denied()))),
    }
}

fn user_json(user: &User) -> Value {
    json!({ "id": user.id, "name": user.name, "username": user.username })
}

/// Mọi người vào được mục và quyền của họ, theo góc nhìn của người gọi.
async fn overview(user: &User, target: &Target) -> laravel::Result<Value> {
    let is_admin = user.has_role("admin").await?;
    let drive_locked = !is_admin && target.touches_drive().await?;
    let mut members = Vec::new();
    for member in target.members().await? {
        members.push(member_json(user, is_admin, drive_locked, &member).await?);
    }
    let (restricted, can_restrict, owner) = match target {
        Target::Folder(folder) => (folder.is_restricted, sharing::inherits(folder).await?, None),
        Target::File(file) => (false, false, User::find(file.user_id).await?),
    };
    Ok(json!({
        "shareable_type": target.kind().as_str(),
        "shareable_id": target.id(),
        "name": target.name(),
        "owner": owner.as_ref().map(user_json),
        "restricted": restricted,
        "can_restrict": can_restrict,
        "can_add": !drive_locked,
        "notice": drive_locked.then(|| Denied::DriveMembers.message()),
        "members": members,
    }))
}

async fn member_json(user: &User, is_admin: bool, drive_locked: bool, member: &Member) -> laravel::Result<Value> {
    let inherited = match &member.inherited_from {
        Some(from) => {
            // Admin của riêng thư mục con không nhất thiết vào được thư mục cha.
            let visible = access_grants::folder_permissions(user.id, from.folder_id).await?.read;
            json!({
                "folder_id": visible.then_some(from.folder_id),
                "folder_name": visible.then_some(from.folder_name.as_str()),
                "relation": from.relation.as_str(),
            })
        }
        None => Value::Null,
    };
    let can_change = member.user.id != user.id && !drive_locked && (is_admin || member.relation != Relation::Admin);
    Ok(json!({
        "user": user_json(&member.user),
        "relation": member.relation.as_str(),
        "direct": member.direct.as_ref().map(|grant| json!({
            "relation": grant.relation.as_str(),
            "expires_at": grant.expires_at,
        })),
        "inherited": inherited,
        "can_change": can_change,
    }))
}

/// POST /api/v1/access/show — `{shareable_type, shareable_id}`.
pub async fn show(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    match managed_target(&user, &body).await? {
        Ok(target) => Ok(respond::ok(overview(&user, &target).await?)),
        Err(response) => Ok(response),
    }
}

/// Người nhận trong body; tài khoản bị khóa coi như không có.
async fn member_of(body: &Value) -> laravel::Result<Result<User, Response>> {
    let Some(user_id) = validate::as_u64(body, "user_id") else {
        return Ok(Err(respond::bad_request(messages::required("user_id"))));
    };
    Ok(User::find(user_id)
        .await?
        .ok_or_else(|| respond::not_found(messages::not_found("Người dùng"))))
}

/// POST /api/v1/access/grant — `{shareable_type, shareable_id, user_id, relation, expires_at?}`. Chia sẻ
/// mới hoặc đổi quyền đang có; thiếu `expires_at` là không có hạn.
pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let target = match managed_target(&user, &body).await? {
        Ok(target) => target,
        Err(response) => return Ok(response),
    };
    let member = match member_of(&body).await? {
        Ok(member) if member.is_disabled() => {
            return Ok(respond::bad_request("Tài khoản này đang bị khóa.".to_string()));
        }
        Ok(member) => member,
        Err(response) => return Ok(response),
    };
    let Some(relation) = validate::as_str(&body, "relation").and_then(Relation::parse) else {
        return Ok(respond::bad_request(messages::in_list("relation")));
    };
    let Ok(expires_at) = parse_expiry(&body) else {
        return Ok(respond::bad_request(messages::regex("expires_at")));
    };
    if let Err(reason) = sharing::grant(&user, &target, &member, relation, expires_at).await? {
        return Ok(denied(&reason));
    }
    Ok(respond::ok_msg("Đã chia sẻ.", overview(&user, &target).await?))
}

/// POST /api/v1/access/revoke — `{shareable_type, shareable_id, user_id}`.
pub async fn destroy(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let target = match managed_target(&user, &body).await? {
        Ok(target) => target,
        Err(response) => return Ok(response),
    };
    let member = match member_of(&body).await? {
        Ok(member) => member,
        Err(response) => return Ok(response),
    };
    if let Err(reason) = sharing::revoke(&user, &target, &member).await? {
        return Ok(denied(&reason));
    }
    Ok(respond::ok_msg(
        "Đã gỡ quyền truy cập.",
        overview(&user, &target).await?,
    ))
}

/// POST /api/v1/access/restrict — `{shareable_id, restricted}`; chỉ dành cho thư mục.
pub async fn restrict(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let mut body = validate::body(&request).await;
    if let Some(map) = body.as_object_mut() {
        map.insert("shareable_type".to_string(), json!("folder"));
    }
    let Some(restricted) = validate::as_bool(&body, "restricted") else {
        return Ok(respond::bad_request(messages::boolean("restricted")));
    };
    let mut folder = match managed_target(&user, &body).await? {
        Ok(Target::Folder(folder)) => folder,
        Ok(Target::File(_)) => return Ok(respond::bad_request(messages::in_list("shareable_type"))),
        Err(response) => return Ok(response),
    };
    if let Err(reason) = sharing::restrict(&user, &folder, restricted).await? {
        return Ok(denied(&reason));
    }
    folder.is_restricted = restricted;
    Ok(respond::ok_msg(
        if restricted {
            "Đã giới hạn truy cập."
        } else {
            "Đã bỏ giới hạn truy cập."
        },
        overview(&user, &Target::Folder(folder)).await?,
    ))
}

/// POST /api/v1/access/candidates — `{shareable_type, shareable_id, q}`; người có thể chia sẻ, tìm theo
/// tên hoặc tài khoản, bỏ dấu.
pub async fn candidates(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    if let Err(response) = managed_target(&user, &body).await? {
        return Ok(response);
    }
    let term = crate::services::accents::search_key(validate::as_str(&body, "q").unwrap_or_default().trim());
    // Chuỗi rỗng không liệt kê cả danh bạ.
    if term.is_empty() {
        return Ok(respond::ok(json!({ "users": [] })));
    }
    let found: Vec<Value> = User::query()
        .filter(User::id.ne(user.id) & User::disabled_at.is_null())
        .order_by(User::name)
        .get()
        .await?
        .iter()
        .filter(|other| {
            crate::services::accents::search_key(&other.name).contains(&term)
                || crate::services::accents::search_key(&other.username).contains(&term)
        })
        .take(MAX_CANDIDATES)
        .map(user_json)
        .collect();
    Ok(respond::ok(json!({ "users": found })))
}
