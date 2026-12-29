//! Chia sẻ (NC-16): `/ocs/v2.php/apps/files_sharing/api/v1/{shares,sharees}`.
//!
//! Client Android đọc shares bằng **XML** (`ShareXMLParser`, không gửi `format=json`), còn
//! sharees bằng JSON; vì vậy phản hồi theo `format`/`Accept`, mặc định XML như OCS.
//!
//! Gán vai trò: admin toàn cầu ở mọi nơi; folder admin chỉ ngoài shared drive. Trong drive,
//! người quản lý mà thêm được tài khoản có sẵn thì đặt lại được mật khẩu của tài khoản đó
//! (xem `TeamScope::account_access`).

use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::{Request, Response};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::models::{File, Folder, ShareLink, User};
use crate::services::accents;
use crate::services::activity_log::{ACTION_SHARE_REVOKED, ACTION_SHARED, ActivityLogService};
use crate::services::nextcloud::dav::access::{Access, RootEntry};
use crate::services::nextcloud::dav::paths::{self, Target};
use crate::services::nextcloud::dav::props::mime_type;
use crate::services::nextcloud::errors::CompatError;
use crate::services::permissions;
use crate::services::quota::QuotaService;
use crate::services::share_links::{CreateError, ROLE_EDITOR, ROLE_VIEWER, ShareLinkService, ShareableKind, is_active};
use crate::services::shared_drives::SharedDriveService;

const SHARE_USER: u64 = 0;
const SHARE_LINK: u64 = 3;
/// Bit quyền của Nextcloud (`OCShare`): 1 đọc, 2 sửa, 4 tạo, 8 xóa, 16 chia sẻ.
const PERMISSION_READ: u64 = 1;
const PERMISSION_WRITE: u64 = 2 | 4 | 8;

/// Id share phải vừa `int` 32 bit của client. Link: bit 30 + id link; thành viên:
/// `folder_id << 14 | user_id`.
// ponytail: tối đa 65 535 folder và 16 383 user cho share thành viên; vượt thì cần bảng
// ánh xạ id (migration).
const LINK_BIT: u64 = 1 << 30;
const USER_BITS: u32 = 14;

fn member_share_id(folder_id: u64, user_id: u64) -> Option<u64> {
    (folder_id < (1 << (30 - USER_BITS)) && user_id < (1 << USER_BITS)).then_some(folder_id << USER_BITS | user_id)
}

fn bad_request(message: &str) -> laravel::Error {
    CompatError::BadRequest(message.to_string()).into()
}

fn forbidden(message: &str) -> laravel::Error {
    CompatError::Forbidden(message.to_string()).into()
}

fn not_found() -> laravel::Error {
    paths::not_found().into()
}

fn query_param(request: &Request, name: &str) -> Option<String> {
    let query = request.uri().query().unwrap_or_default();
    url::form_urlencoded::parse(query.as_bytes())
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

/// Trường của body form hoặc JSON, dưới dạng chuỗi. `Some("")` là client gửi giá trị rỗng.
fn field(body: &Value, name: &str) -> Option<String> {
    Some(match body.get(name)? {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    })
}

// ----------------------------------------------------------------- phản hồi

fn respond(request: &Request, result: laravel::Result<Value>) -> laravel::Result<Response> {
    let (status, message, data) = match result {
        Ok(data) => (200, "OK".to_string(), data),
        Err(error) if error.status().as_u16() < 500 => (error.status().as_u16(), error.to_string(), json!([])),
        Err(error) => return Err(error),
    };
    let meta = json!({
        "status": if status == 200 { "ok" } else { "failure" },
        "statuscode": status,
        "message": message,
    });
    let json_wanted = query_param(request, "format").as_deref() == Some("json")
        || request
            .header("accept")
            .is_some_and(|accept| accept.contains("application/json"));
    if json_wanted {
        return Ok(Json(json!({ "ocs": { "meta": meta, "data": data } })).with_status(status));
    }
    let mut xml = String::from("<?xml version=\"1.0\"?>\n<ocs>");
    write_xml(&mut xml, "meta", &meta);
    write_xml(&mut xml, "data", &data);
    xml.push_str("</ocs>\n");
    Ok(xml
        .with_status(status)
        .with_header("content-type", "application/xml; charset=utf-8"))
}

fn write_xml(out: &mut String, tag: &str, value: &Value) {
    out.push_str(&format!("<{tag}>"));
    match value {
        Value::Null => {}
        Value::String(text) => out.push_str(&quick_xml::escape::escape(text)),
        Value::Array(items) => items.iter().for_each(|item| write_xml(out, "element", item)),
        // Parser của client tạo share khi gặp `id`, nên `id` phải đứng trước `url`/`token`.
        Value::Object(map) => {
            if let Some(id) = map.get("id") {
                write_xml(out, "id", id);
            }
            map.iter()
                .filter(|(key, _)| *key != "id")
                .for_each(|(key, item)| write_xml(out, key, item));
        }
        other => out.push_str(&other.to_string()),
    }
    out.push_str(&format!("</{tag}>"));
}

// ----------------------------------------------------------------- dựng share

/// Mục được chia sẻ, kèm path theo gốc DAV của người gọi.
#[derive(Clone)]
struct Item {
    kind: ShareableKind,
    id: u64,
    name: String,
    path: String,
}

/// Path theo gốc DAV của người gọi; folder ngoài tầm với chỉ còn tên.
async fn folder_path(entries: &[RootEntry], folder: &Folder) -> laravel::Result<String> {
    let mut names = Vec::new();
    let mut current = folder.clone();
    loop {
        if let Some(entry) = entries.iter().find(|entry| entry.folder.id == current.id) {
            names.push(entry.name.clone());
            break;
        }
        names.push(current.name.clone());
        match current.parent().await? {
            Some(parent) => current = parent,
            None => return Ok(format!("/{}", folder.name)),
        }
    }
    names.reverse();
    Ok(format!("/{}", names.join("/")))
}

async fn folder_item(entries: &[RootEntry], folder: &Folder) -> laravel::Result<Item> {
    Ok(Item {
        kind: ShareableKind::Folder,
        id: folder.id,
        name: folder.name.clone(),
        path: folder_path(entries, folder).await?,
    })
}

async fn file_item(entries: &[RootEntry], file: &File) -> laravel::Result<Item> {
    let parent = Folder::find_alive(file.folder_id).await?.ok_or_else(not_found)?;
    let name = file.name.clone().unwrap_or_default();
    let path = format!("{}/{name}", folder_path(entries, &parent).await?);
    Ok(Item {
        kind: ShareableKind::File,
        id: file.id,
        name,
        path,
    })
}

fn share_json(item: &Item, id: u64, share_type: u64, permissions: u64, owner: Option<&User>) -> Value {
    let owner_id = owner.map(|user| user.username.clone()).unwrap_or_default();
    let owner_name = owner.map(|user| user.name.clone()).unwrap_or_default();
    let mimetype = match item.kind {
        ShareableKind::Folder => "httpd/unix-directory".to_string(),
        ShareableKind::File => mime_type(&item.name),
    };
    json!({
        "id": id,
        "share_type": share_type,
        "item_type": item.kind.as_str(),
        "item_source": item.id,
        "file_source": item.id,
        "path": item.path,
        "file_target": format!("/{}", item.name),
        "mimetype": mimetype,
        "permissions": permissions,
        "uid_owner": owner_id,
        "displayname_owner": owner_name,
        "uid_file_owner": owner_id,
        "displayname_file_owner": owner_name,
        "stime": 0,
        "expiration": null,
        "note": "",
        "label": "",
        "hide_download": 0,
        "mail_send": 0,
        "has_preview": false,
    })
}

fn role_permissions(role: &str) -> u64 {
    match role {
        "admin" => PERMISSION_READ | PERMISSION_WRITE | 16,
        ROLE_EDITOR => PERMISSION_READ | 2 | 4,
        _ => PERMISSION_READ,
    }
}

fn role_for(permissions: u64) -> &'static str {
    if permissions & PERMISSION_WRITE != 0 {
        ROLE_EDITOR
    } else {
        ROLE_VIEWER
    }
}

/// Link: `token` chỉ có lúc tạo (DB giữ hash). Luôn trả phần tử `token` vì client Android
/// gọi `getToken().length()` không kiểm null.
async fn link_json(item: &Item, link: &ShareLink, token: Option<&str>, origin: &str) -> laravel::Result<Value> {
    let creator = User::find(link.created_by).await?;
    let mut share = share_json(
        item,
        LINK_BIT | link.id,
        SHARE_LINK,
        role_permissions(&link.role),
        creator.as_ref(),
    );
    share["stime"] = json!(link.created_at.as_second());
    share["expiration"] = json!(link.expires_at.map(|at| at.strftime("%Y-%m-%d 00:00:00").to_string()));
    share["hide_download"] = json!(u8::from(link.block_download));
    share["token"] = json!(token);
    share["url"] = json!(token.map(|token| format!("{origin}/s/{token}")));
    Ok(share)
}

async fn link_shares(item: &Item, origin: &str) -> laravel::Result<Vec<Value>> {
    let mut shares = Vec::new();
    for link in ShareLinkService::list_active(item.kind, item.id).await? {
        shares.push(link_json(item, &link, None, origin).await?);
    }
    Ok(shares)
}

async fn member_json(item: &Item, owner: &User, member: &User, role: &str) -> laravel::Result<Option<Value>> {
    let Some(id) = member_share_id(item.id, member.id) else {
        return Ok(None);
    };
    let mut share = share_json(item, id, SHARE_USER, role_permissions(role), Some(owner));
    let role_name = format!("Folder.{}.{role}", item.id);
    let since = permissions::roles_with_created_at(member.id)
        .await?
        .into_iter()
        .find(|(name, _)| *name == role_name)
        .and_then(|(_, at)| at);
    share["stime"] = json!(since.map_or(0, |at| at.as_second()));
    share["share_with"] = json!(member.username);
    share["share_with_displayname"] = json!(member.name);
    Ok(Some(share))
}

/// Mỗi thành viên một share, theo vai trò cao nhất; bỏ chính người gọi.
async fn member_shares(item: &Item, caller: &User) -> laravel::Result<Vec<Value>> {
    let Some(folder) = Folder::find_alive(item.id).await? else {
        return Ok(Vec::new());
    };
    let members = folder.members().await?;
    let mut seen = vec![caller.id];
    let mut shares = Vec::new();
    for (role, users) in [
        ("admin", members.admin),
        (ROLE_EDITOR, members.editors),
        (ROLE_VIEWER, members.viewers),
    ] {
        for member in users {
            if !seen.contains(&member.id) {
                seen.push(member.id);
                shares.extend(member_json(item, caller, &member, role).await?);
            }
        }
    }
    Ok(shares)
}

// ----------------------------------------------------------------- liệt kê

/// Share của một mục mà người gọi được quản lý; không quản lý được thì danh sách rỗng
/// (client gọi endpoint này mỗi lần mở chi tiết, 403 sẽ hiện lỗi).
async fn item_shares(access: &Access, item: &Item, origin: &str) -> laravel::Result<Vec<Value>> {
    let mut shares = Vec::new();
    if item.kind == ShareableKind::Folder && access.is_folder_admin(item.id) {
        shares.extend(member_shares(item, &access.user).await?);
    }
    if ShareLinkService::can_manage(access.user.id, item.kind, item.id).await? {
        shares.extend(link_shares(item, origin).await?);
    }
    Ok(shares)
}

async fn path_shares(access: &Access, request: &Request, path: &str) -> laravel::Result<Vec<Value>> {
    let origin = request.origin();
    let entries = access.root_entries().await?;
    let segments: Vec<String> = path
        .split('/')
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect();
    let target = paths::resolve(access, &segments).await?;
    if query_param(request, "subfiles").as_deref() == Some("true") {
        let (folders, files) = match target {
            Target::Root => (entries.iter().map(|entry| entry.folder.clone()).collect(), Vec::new()),
            Target::Folder(folder) => (
                Folder::children_alive(folder.id).await?,
                File::alive_in_folder(folder.id).await?,
            ),
            Target::File(_) => return Err(bad_request("subfiles chỉ dùng cho thư mục.")),
        };
        let mut shares = Vec::new();
        for folder in folders.iter().filter(|folder| access.can_enter(folder)) {
            shares.extend(item_shares(access, &folder_item(&entries, folder).await?, &origin).await?);
        }
        for file in &files {
            shares.extend(item_shares(access, &file_item(&entries, file).await?, &origin).await?);
        }
        return Ok(shares);
    }
    match target {
        Target::Root => Ok(Vec::new()),
        Target::Folder(folder) => item_shares(access, &folder_item(&entries, &folder).await?, &origin).await,
        // File được chia sẻ qua folder chứa nó (NC-16), cộng link riêng của file.
        Target::File(file) => {
            let mut shares = item_shares(access, &file_item(&entries, &file).await?, &origin).await?;
            if let Some(parent) = Folder::find_alive(file.folder_id).await?
                && access.can_enter(&parent)
            {
                shares.extend(item_shares(access, &folder_item(&entries, &parent).await?, &origin).await?);
            }
            Ok(shares)
        }
    }
}

/// Folder cao nhất người gọi có một trong các vai trò `wanted`.
async fn top_folders(user: &User, wanted: &[&str]) -> laravel::Result<Vec<(Folder, String)>> {
    let mut roles = Vec::new();
    for name in user.role_names().await? {
        let parts: Vec<&str> = name.split('.').collect();
        if let ["Folder", id, role] = parts[..]
            && wanted.contains(&role)
            && let Ok(id) = id.parse::<u64>()
        {
            roles.push((id, role.to_string()));
        }
    }
    let mut folders = Vec::new();
    for (id, role) in &roles {
        if let Some(folder) = Folder::find_alive(*id).await?
            && !roles.iter().any(|(other, _)| Some(*other) == folder.folder_id)
        {
            folders.push((folder, role.clone()));
        }
    }
    folders.sort_by_key(|(folder, _)| folder.id);
    Ok(folders)
}

/// Người tạo folder theo nhật ký; DB không có cột người tạo.
async fn creator_of(folder_id: u64) -> laravel::Result<Option<u64>> {
    let subject = folder_id.to_string();
    let causer = db::query!(
        "SELECT causer_id FROM activity_log WHERE description = 'created' \
         AND subject_type = 'App\\Models\\Folder' AND subject_id = {subject} ORDER BY id LIMIT 1"
    )
    .scalar::<Option<String>>()
    .await?;
    Ok(causer.flatten().and_then(|id| id.parse().ok()))
}

async fn shared_with_me(access: &Access) -> laravel::Result<Vec<Value>> {
    let user = &access.user;
    let entries = access.root_entries().await?;
    let mut shares = Vec::new();
    for (folder, role) in top_folders(user, &["admin", ROLE_EDITOR, ROLE_VIEWER]).await? {
        let creator = creator_of(folder.id).await?;
        if creator == Some(user.id) {
            continue;
        }
        let owner = match creator {
            Some(id) => User::find(id).await?,
            None => folder
                .members()
                .await?
                .admin
                .into_iter()
                .find(|admin| admin.id != user.id),
        };
        let item = folder_item(&entries, &folder).await?;
        if let Some(mut share) = member_json(&item, user, user, &role).await? {
            let owner_id = owner.as_ref().map(|owner| owner.username.clone()).unwrap_or_default();
            let owner_name = owner.map(|owner| owner.name).unwrap_or_default();
            for key in ["uid_owner", "uid_file_owner"] {
                share[key] = json!(owner_id);
            }
            for key in ["displayname_owner", "displayname_file_owner"] {
                share[key] = json!(owner_name);
            }
            shares.push(share);
        }
    }
    Ok(shares)
}

/// Không có `path`: link người gọi tạo và thành viên của các folder họ quản trị.
async fn my_shares(access: &Access, origin: &str) -> laravel::Result<Vec<Value>> {
    let entries = access.root_entries().await?;
    let mut shares = Vec::new();
    for (folder, _) in top_folders(&access.user, &["admin"]).await? {
        shares.extend(member_shares(&folder_item(&entries, &folder).await?, &access.user).await?);
    }
    let links = ShareLink::query()
        .filter(ShareLink::created_by.eq(access.user.id) & ShareLink::revoked_at.is_null())
        .order_by(ShareLink::id)
        .get()
        .await?;
    for link in links {
        if let Some(item) = link_item(&entries, &link).await? {
            shares.push(link_json(&item, &link, None, origin).await?);
        }
    }
    Ok(shares)
}

/// Mục của một link còn hiệu lực; `None` khi link đã hết hạn/thu hồi hoặc mục đã mất.
async fn link_item(entries: &[RootEntry], link: &ShareLink) -> laravel::Result<Option<Item>> {
    if !is_active(link.expires_at, link.revoked_at, laravel::now().into()) {
        return Ok(None);
    }
    Ok(match ShareableKind::parse(&link.shareable_type) {
        Some(ShareableKind::Folder) => match Folder::find_alive(link.shareable_id).await? {
            Some(folder) => Some(folder_item(entries, &folder).await?),
            None => None,
        },
        Some(ShareableKind::File) => match File::find_alive(link.shareable_id).await? {
            Some(file) => Some(file_item(entries, &file).await?),
            None => None,
        },
        None => None,
    })
}

// ----------------------------------------------------------------- id share

enum Share {
    Link(ShareLink, Item),
    Member {
        item: Item,
        folder: Folder,
        member: User,
        role: &'static str,
    },
}

/// Share theo id mà người gọi được xem: không thấy → 404, thấy mà không quản lý → 403.
async fn find_share(access: &Access, id: u64) -> laravel::Result<Share> {
    let entries = access.root_entries().await?;
    if id & LINK_BIT != 0 {
        let link = ShareLinkService::find(id ^ LINK_BIT).await?.ok_or_else(not_found)?;
        let item = link_item(&entries, &link).await?.ok_or_else(not_found)?;
        if !ShareLinkService::can_manage(access.user.id, item.kind, item.id).await? {
            return Err(forbidden("Bạn không quản lý liên kết này."));
        }
        return Ok(Share::Link(link, item));
    }
    let folder = Folder::find_alive(id >> USER_BITS).await?.ok_or_else(not_found)?;
    if !access.can_enter(&folder) {
        return Err(not_found());
    }
    let member = User::find(id & ((1 << USER_BITS) - 1)).await?.ok_or_else(not_found)?;
    let role = member_role(&folder, &member).await?.ok_or_else(not_found)?;
    let item = folder_item(&entries, &folder).await?;
    Ok(Share::Member {
        item,
        folder,
        member,
        role,
    })
}

async fn member_role(folder: &Folder, user: &User) -> laravel::Result<Option<&'static str>> {
    for role in ["admin", ROLE_EDITOR, ROLE_VIEWER] {
        if folder.has_role(user, role).await? {
            return Ok(Some(role));
        }
    }
    Ok(None)
}

/// Xem chú thích đầu module. Vai trò gán đệ quy xuống cây, nên folder *chứa* gốc drive cũng
/// bị chặn.
async fn ensure_may_assign(access: &Access, folder: &Folder, member: &User) -> laravel::Result<()> {
    if member.id == access.user.id {
        return Err(bad_request("Không thể đổi quyền của chính mình."));
    }
    if access.is_admin {
        return Ok(());
    }
    if !access.is_folder_admin(folder.id) {
        return Err(forbidden("Bạn không quản lý thư mục này."));
    }
    // Người tạo thư mục con là admin của nó; không cho họ gỡ chủ thư mục cha ra khỏi đó.
    if member_role(folder, member).await? == Some("admin") {
        return Err(forbidden("Chỉ quản trị viên đổi được quyền của một quản trị thư mục."));
    }
    if QuotaService::drive_for_folder(folder.id).await?.is_some()
        || SharedDriveService::tree_holds_drive_root(folder.id).await?
    {
        return Err(forbidden("Thành viên của drive dùng chung do quản trị viên quản lý."));
    }
    Ok(())
}

async fn set_role(folder: &Folder, member: &User, role: &str) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        for other in crate::models::ROLES {
            if other != role {
                folder.remove_roles_from_user(member, other).await?;
            }
        }
        folder.assign_roles_to_user(member, role).await
    })
    .await
}

// ----------------------------------------------------------------- handler

/// `GET shares?path=&subfiles=&shared_with_me=`.
pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let result = list(&user, &request).await;
    respond(&request, result)
}

async fn list(user: &User, request: &Request) -> laravel::Result<Value> {
    let access = Access::load(user).await?;
    let shares = if query_param(request, "shared_with_me").as_deref() == Some("true") {
        shared_with_me(&access).await?
    } else {
        match query_param(request, "path") {
            Some(path) => path_shares(&access, request, &path).await?,
            None => my_shares(&access, &request.origin()).await?,
        }
    };
    Ok(Value::Array(shares))
}

/// `GET shares/{id}`: client gọi lại sau khi tạo/sửa.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    request: Request,
) -> laravel::Result<Response> {
    let result = one(&user, id, &request).await.map(|share| json!([share]));
    respond(&request, result)
}

async fn one(user: &User, id: u64, request: &Request) -> laravel::Result<Value> {
    let access = Access::load(user).await?;
    match find_share(&access, id).await? {
        Share::Link(link, item) => link_json(&item, &link, None, &request.origin()).await,
        Share::Member { item, member, role, .. } => {
            if !access.is_folder_admin(item.id) && member.id != user.id {
                return Err(forbidden("Bạn không quản lý thư mục này."));
            }
            member_json(&item, user, &member, role).await?.ok_or_else(not_found)
        }
    }
}

/// `POST shares`.
pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let result = create(&user, &request).await;
    respond(&request, result)
}

async fn create(user: &User, request: &Request) -> laravel::Result<Value> {
    let body = request.parse::<Value>().unwrap_or(Value::Null);
    let access = Access::load(user).await?;
    let path = field(&body, "path").ok_or_else(|| bad_request("Thiếu path."))?;
    let permissions = field(&body, "permissions")
        .and_then(|value| value.parse().ok())
        .unwrap_or(PERMISSION_READ);
    let segments: Vec<String> = path
        .split('/')
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect();
    let target = paths::resolve(&access, &segments).await?;
    match field(&body, "shareType").as_deref() {
        Some("0") => {
            let folder = match target {
                Target::Folder(folder) => folder,
                Target::File(_) => return Err(bad_request("Chỉ chia sẻ được thư mục cho người dùng.")),
                Target::Root => return Err(forbidden("Không chia sẻ được thư mục gốc.")),
            };
            let share_with = field(&body, "shareWith").unwrap_or_default();
            let member = User::query()
                .filter(User::username.eq(share_with.as_str()))
                .first()
                .await?
                .filter(|member| !member.is_disabled())
                .ok_or_else(|| CompatError::NotFound("Không tìm thấy người dùng.".to_string()))?;
            // Kiểm quyền trước khi tiết lộ ai đang là thành viên.
            ensure_may_assign(&access, &folder, &member).await?;
            if member_role(&folder, &member).await?.is_some() {
                return Err(forbidden("Thư mục đã được chia sẻ cho người này."));
            }
            if member_share_id(folder.id, member.id).is_none() {
                return Err(forbidden("Vượt giới hạn id chia sẻ."));
            }
            let role = role_for(permissions);
            set_role(&folder, &member, role).await?;
            log_share(
                user,
                ACTION_SHARED,
                ShareableKind::Folder,
                folder.id,
                json!({ "user_id": member.id, "role": role }),
            )
            .await;
            let item = folder_item(&access.root_entries().await?, &folder).await?;
            member_json(&item, user, &member, role).await?.ok_or_else(not_found)
        }
        Some("3") => {
            if field(&body, "password").is_some_and(|password| !password.is_empty()) {
                return Err(bad_request("LaraNAS không hỗ trợ mật khẩu cho liên kết."));
            }
            let entries = access.root_entries().await?;
            let item = match target {
                Target::Folder(folder) => folder_item(&entries, &folder).await?,
                Target::File(file) => file_item(&entries, &file).await?,
                Target::Root => return Err(forbidden("Không chia sẻ được thư mục gốc.")),
            };
            if !ShareLinkService::can_manage(user.id, item.kind, item.id).await? {
                return Err(forbidden("Bạn không quản lý mục này."));
            }
            let expires_at = expiry(&body)?.flatten();
            let created =
                ShareLinkService::create(user.id, item.kind, item.id, role_for(permissions), expires_at, false)
                    .await
                    .map_err(link_error)?;
            let props = json!({ "share_link_id": created.link.id, "role": created.link.role });
            log_share(user, ACTION_SHARED, item.kind, item.id, props).await;
            link_json(&item, &created.link, Some(&created.token), &request.origin()).await
        }
        _ => Err(bad_request("shareType không được hỗ trợ.")),
    }
}

/// `expireDate=yyyy-MM-dd`: `None` = không gửi, `Some(None)` = xóa hạn. Hết hạn lúc 00:00 UTC.
fn expiry(body: &Value) -> laravel::Result<Option<Option<Timestamp>>> {
    match field(body, "expireDate") {
        None => Ok(None),
        Some(date) if date.is_empty() => Ok(Some(None)),
        Some(date) => format!("{date}T00:00:00Z")
            .parse()
            .map(|at| Some(Some(at)))
            .map_err(|_| bad_request("expireDate phải có dạng yyyy-MM-dd.")),
    }
}

fn link_error(error: CreateError) -> laravel::Error {
    match error {
        CreateError::InvalidRole => bad_request("Quyền không hợp lệ."),
        CreateError::ExpiryInPast => bad_request("Thời điểm hết hạn phải ở tương lai."),
        CreateError::TargetNotFound => not_found(),
        CreateError::Db(error) => error,
    }
}

async fn log_share(user: &User, action: &str, kind: ShareableKind, id: u64, props: Value) {
    ActivityLogService::record(Some(user.id), action, kind, id, Some(props)).await;
}

/// `PUT shares/{id}`: `permissions`, và với link thêm `expireDate`, `hideDownload`.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    request: Request,
) -> laravel::Result<Response> {
    // `element` (không phải dữ liệu phẳng như lúc tạo): client đọc đủ trường sau khi sửa.
    let result = change(&user, id, &request).await.map(|share| json!([share]));
    respond(&request, result)
}

async fn change(user: &User, id: u64, request: &Request) -> laravel::Result<Value> {
    let body = request.parse::<Value>().unwrap_or(Value::Null);
    if field(&body, "password").is_some_and(|password| !password.is_empty()) {
        return Err(bad_request("LaraNAS không hỗ trợ mật khẩu cho liên kết."));
    }
    let access = Access::load(user).await?;
    let role = field(&body, "permissions")
        .and_then(|value| value.parse().ok())
        .map(role_for);
    match find_share(&access, id).await? {
        Share::Link(link, item) => {
            let hide = field(&body, "hideDownload").map(|value| value == "true" || value == "1");
            let link = ShareLinkService::update(link.id, role, expiry(&body)?, hide)
                .await
                .map_err(link_error)?
                .ok_or_else(not_found)?;
            link_json(&item, &link, None, &request.origin()).await
        }
        Share::Member {
            item,
            folder,
            member,
            role: current,
        } => {
            ensure_may_assign(&access, &folder, &member).await?;
            let role = match role {
                Some(role) => {
                    set_role(&folder, &member, role).await?;
                    role
                }
                None => current,
            };
            member_json(&item, user, &member, role).await?.ok_or_else(not_found)
        }
    }
}

/// `DELETE shares/{id}`.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    request: Request,
) -> laravel::Result<Response> {
    let result = remove(&user, id).await;
    respond(&request, result)
}

async fn remove(user: &User, id: u64) -> laravel::Result<Value> {
    let access = Access::load(user).await?;
    match find_share(&access, id).await? {
        Share::Link(link, item) => {
            ShareLinkService::revoke(link.id).await?;
            log_share(
                user,
                ACTION_SHARE_REVOKED,
                item.kind,
                item.id,
                json!({ "share_link_id": link.id }),
            )
            .await;
        }
        Share::Member { folder, member, .. } => {
            ensure_may_assign(&access, &folder, &member).await?;
            db::transaction(async |_tx| {
                for role in crate::models::ROLES {
                    folder.remove_roles_from_user(&member, role).await?;
                }
                Ok(())
            })
            .await?;
            log_share(
                user,
                ACTION_SHARE_REVOKED,
                ShareableKind::Folder,
                folder.id,
                json!({ "user_id": member.id }),
            )
            .await;
        }
    }
    Ok(json!([]))
}

/// `GET sharees?search=&page=&perPage=`: client yêu cầu đủ các nhóm, kể cả nhóm rỗng.
pub async fn sharees(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let result = search_users(&user, &request).await;
    respond(&request, result)
}

async fn search_users(user: &User, request: &Request) -> laravel::Result<Value> {
    let term = accents::search_key(&query_param(request, "search").unwrap_or_default());
    let number = |name: &str, default: usize| {
        query_param(request, name)
            .and_then(|value| value.parse().ok())
            .unwrap_or(default)
            .max(1)
    };
    let (page, per_page) = (number("page", 1), number("perPage", 50).min(200));
    let (mut exact, mut partial) = (Vec::new(), Vec::new());
    // Chuỗi rỗng không liệt kê cả danh bạ.
    if !term.is_empty() {
        let found = User::query()
            .filter(User::id.ne(user.id) & User::disabled_at.is_null())
            .order_by(User::id)
            .get()
            .await?
            .into_iter()
            .filter(|other| {
                accents::search_key(&other.name).contains(&term) || accents::search_key(&other.username).contains(&term)
            })
            .skip((page - 1).saturating_mul(per_page))
            .take(per_page);
        for other in found {
            let entry = json!({ "label": other.name, "value": { "shareType": 0, "shareWith": other.username } });
            if accents::search_key(&other.username) == term {
                exact.push(entry);
            } else {
                partial.push(entry);
            }
        }
    }
    Ok(json!({
        "exact": { "users": exact, "groups": [], "remotes": [], "remote_groups": [], "emails": [] },
        "users": partial, "groups": [], "remotes": [], "remote_groups": [], "emails": [],
    }))
}
