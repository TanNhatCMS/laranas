//! Handler Share_Link (Req 6): tao / liet ke / thu hoi (can dang nhap, chi
//! chu so huu hoac admin) va truy cap cong khai bang token (khong can tai
//! khoan). `/view/{base64}` khong bi dong den (Req 6.10).
use laravel::auth::Authenticated;
use laravel::http::Streamed;
use laravel::prelude::*;
use laravel::stream::TryStreamExt;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::http::handlers::{file_previews, files};
use crate::http::{respond, serialize, validate};
use crate::models::{File, Folder, ShareLink, User};
use crate::services::activity_log::{ACTION_DOWNLOADED, ACTION_SHARE_REVOKED, ACTION_SHARED, ActivityLogService};
use crate::services::share_links::{CreateError, ResolvedShareLink, ShareLinkService, ShareableKind};
use crate::services::thumbnails::ThumbnailService;
use crate::services::{access_grants::FolderPermissions, file_disk, messages};

/// Thong diep chung cho moi token khong dung duoc (khong ton tai, het han,
/// da thu hoi, dich da xoa): khong lo metadata (Req 6.3).
fn invalid_link() -> Response {
    respond::not_found("Liên kết chia sẻ không tồn tại hoặc đã hết hạn.")
}

/// `expires_at` nhan so giay epoch hoac chuoi RFC 3339 co offset; `null` /
/// vang mat = khong het han. Sai dinh dang -> `Err(())`.
pub(crate) fn parse_expiry(body: &Value) -> Result<Option<Timestamp>, ()> {
    match body.get("expires_at") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => {
            let secs = n.as_i64().ok_or(())?;
            Timestamp::from_second(secs).map(Some).map_err(|_| ())
        }
        Some(Value::String(s)) => s.parse::<Timestamp>().map(Some).map_err(|_| ()),
        Some(_) => Err(()),
    }
}

pub(crate) fn parse_target(body: &Value) -> Option<(ShareableKind, u64)> {
    let kind = ShareableKind::parse(validate::as_str(body, "shareable_type")?)?;
    let id = validate::as_u64(body, "shareable_id")?;
    Some((kind, id))
}

/// POST /api/v1/share-links/create — `{shareable_type, shareable_id, role,
/// expires_at?, block_download?}`. Token tho chi tra o day (Req 6.9).
pub async fn create(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some((kind, shareable_id)) = parse_target(&body) else {
        return Ok(respond::bad_request(messages::required("shareable_type, shareable_id")));
    };
    let Some(role) = validate::as_str(&body, "role") else {
        return Ok(respond::bad_request(messages::required("role")));
    };
    let Ok(expires_at) = parse_expiry(&body) else {
        return Ok(respond::bad_request(messages::regex("expires_at")));
    };
    let block_download = match body.get("block_download") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Ok(respond::bad_request(messages::boolean("block_download"))),
    };

    if !ShareLinkService::can_manage(user.id, kind, shareable_id).await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }

    match ShareLinkService::create(user.id, kind, shareable_id, role, expires_at, block_download).await {
        Ok(created) => {
            let props = json!({
                "share_link_id": created.link.id,
                "role": created.link.role,
                "block_download": created.link.block_download,
            });
            ActivityLogService::record(Some(user.id), ACTION_SHARED, kind, shareable_id, Some(props)).await;
            let mut data = link_json(&created.link, Some(&user.name));
            data["token"] = json!(created.token);
            Ok(respond::ok_msg("Đã tạo liên kết chia sẻ.", data))
        }
        Err(CreateError::InvalidRole) => Ok(respond::bad_request(messages::in_list("role"))),
        Err(CreateError::ExpiryInPast) => Ok(respond::bad_request("Thời điểm hết hạn phải ở tương lai.")),
        Err(CreateError::TargetNotFound) => Ok(respond::not_found(messages::not_found("mục chia sẻ"))),
        Err(CreateError::Db(err)) => Err(err),
    }
}

/// POST /api/v1/share-links/list — `{shareable_type, shareable_id}`. Moi muc:
/// id, role, expires_at, block_download, created_by, created_at (khong co
/// token, Req 6.6).
pub async fn list(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some((kind, shareable_id)) = parse_target(&body) else {
        return Ok(respond::bad_request(messages::required("shareable_type, shareable_id")));
    };
    if !ShareLinkService::can_manage(user.id, kind, shareable_id).await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    let links = ShareLinkService::list_active(kind, shareable_id).await?;
    let mut items = Vec::with_capacity(links.len());
    for link in &links {
        let creator = User::find(link.created_by).await?;
        items.push(link_json(link, creator.as_ref().map(|u| u.name.as_str())));
    }
    Ok(respond::ok(json!({ "share_links": items })))
}

/// POST /api/v1/share-links/revoke — `{id}`. Idempotent.
pub async fn revoke(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = validate::as_u64(&body, "id") else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let Some(link) = ShareLinkService::find(id).await? else {
        return Ok(respond::not_found(messages::not_found("liên kết chia sẻ")));
    };
    let Some(kind) = ShareableKind::parse(&link.shareable_type) else {
        return Ok(respond::not_found(messages::not_found("liên kết chia sẻ")));
    };
    if !ShareLinkService::can_manage(user.id, kind, link.shareable_id).await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    ShareLinkService::revoke(id).await?;
    ActivityLogService::record(
        Some(user.id),
        ACTION_SHARE_REVOKED,
        kind,
        link.shareable_id,
        Some(json!({ "share_link_id": id })),
    )
    .await;
    Ok(respond::ok_msg("Đã thu hồi liên kết chia sẻ.", json!({ "id": id })))
}

/// Cac truong cua mot Share_Link khi liet ke (Req 6.6); khong bao gio co
/// `token` hay `token_hash`.
fn link_json(link: &ShareLink, creator_name: Option<&str>) -> Value {
    json!({
        "id": link.id,
        "shareable_type": link.shareable_type,
        "shareable_id": link.shareable_id,
        "role": link.role,
        "expires_at": link.expires_at,
        "block_download": link.block_download,
        "created_by": link.created_by,
        "created_by_name": creator_name,
        "created_at": link.created_at,
    })
}

fn access_perms(resolved: &ResolvedShareLink) -> FolderPermissions {
    FolderPermissions {
        create: resolved.access.create,
        read: resolved.access.read,
        update: resolved.access.update,
        delete: resolved.access.delete,
    }
}

/// Folder `target` nam trong cay con cua `root` (hoac chinh `root`).
async fn folder_in_subtree(root: u64, target: u64) -> laravel::Result<bool> {
    let mut current = Some(target);
    // Gioi han do sau de khong lap vo han neu du lieu bi vong.
    for _ in 0..1024 {
        match current {
            Some(id) if id == root => return Ok(true),
            Some(id) => match Folder::find_alive(id).await? {
                Some(folder) => current = folder.folder_id,
                None => return Ok(false),
            },
            None => return Ok(false),
        }
    }
    Ok(false)
}

/// POST /api/v1/share/access — cong khai, `{token, folder_id?}`. Tra metadata
/// cua muc duoc chia se (file, hoac folder + noi dung) va quyen cua link.
pub async fn access(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(token) = validate::as_str(&body, "token") else {
        return Ok(invalid_link());
    };
    let Some(resolved) = ShareLinkService::resolve(token).await? else {
        return Ok(invalid_link());
    };
    let perms = access_perms(&resolved);
    let link_info = json!({
        "role": resolved.link.role,
        "expires_at": resolved.link.expires_at,
        "block_download": resolved.link.block_download,
        "can_download": resolved.access.download,
    });

    match resolved.kind {
        ShareableKind::File => {
            let Some(file) = File::find_alive(resolved.link.shareable_id).await? else {
                return Ok(invalid_link());
            };
            let upload_by = file.upload_by_name().await?;
            Ok(respond::ok(json!({
                "type": "file",
                "link": link_info,
                "file": serialize::file_json(&file, &perms, &upload_by),
            })))
        }
        ShareableKind::Folder => {
            let root_id = resolved.link.shareable_id;
            let folder_id = validate::as_u64(&body, "folder_id").unwrap_or(root_id);
            if !folder_in_subtree(root_id, folder_id).await? {
                return Ok(invalid_link());
            }
            let Some(folder) = Folder::find_alive(folder_id).await? else {
                return Ok(invalid_link());
            };
            let folders: Vec<Value> = Folder::children_alive(folder_id)
                .await?
                .iter()
                .map(|f| serialize::folder_json(f, &perms))
                .collect();
            let mut files = Vec::new();
            for file in File::alive_in_folder(folder_id).await? {
                let upload_by = file.upload_by_name().await?;
                files.push(serialize::file_json(&file, &perms, &upload_by));
            }
            Ok(respond::ok(json!({
                "type": "folder",
                "link": link_info,
                "folder": serialize::folder_json(&folder, &perms),
                "folders": folders,
                "files": files,
            })))
        }
    }
}

/// POST /api/v1/share/thumbnail — cong khai, `{token, file_id?}`. Cung dieu
/// kien truy cap voi `content` che do preview (link con hieu luc, file nam
/// trong pham vi link, quyen `read`); `block_download` van cho xem thumbnail.
pub async fn thumbnail(request: Request) -> laravel::Result<Response> {
    let body = validate::body(&request).await;
    match readable_shared_file(&body).await? {
        Ok(file) => Ok(files::thumbnail_response(
            ThumbnailService::load_or_placeholder(&file).await,
        )),
        Err(response) => Ok(response),
    }
}

/// POST /api/v1/share/preview — cong khai, `{token, file_id?}`: ban xem truoc noi dung (Word, Excel,
/// PowerPoint, txt, csv, md) cua file trong link, nhu `POST /api/v1/file/office-preview`. Cung dieu
/// kien voi `content` che do preview: `block_download` van cho xem.
pub async fn preview(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    match readable_shared_file(&body).await? {
        Ok(file) => file_previews::preview_response(&file).await,
        Err(response) => Ok(response),
    }
}

/// File ma link (`token`, `file_id` khi link la folder) cho phep xem: link con hieu luc, file nam
/// trong pham vi link, quyen `read`. `Err` la response loi tra thang cho client.
async fn readable_shared_file(body: &Value) -> laravel::Result<Result<File, Response>> {
    let Some(token) = validate::as_str(body, "token") else {
        return Ok(Err(invalid_link()));
    };
    let Some(resolved) = ShareLinkService::resolve(token).await? else {
        return Ok(Err(invalid_link()));
    };
    let file_id = match resolved.kind {
        ShareableKind::File => resolved.link.shareable_id,
        ShareableKind::Folder => match validate::as_u64(body, "file_id") {
            Some(id) => id,
            None => return Ok(Err(respond::bad_request(messages::required("file_id")))),
        },
    };
    let Some(file) = File::find_alive(file_id).await? else {
        return Ok(Err(invalid_link()));
    };
    if resolved.kind == ShareableKind::Folder && !folder_in_subtree(resolved.link.shareable_id, file.folder_id).await? {
        return Ok(Err(invalid_link()));
    }
    if !resolved.access.read {
        return Ok(Err(respond::forbidden(messages::permission_denied())));
    }
    Ok(Ok(file))
}

/// POST /api/v1/share/content — cong khai, `{token, file_id?, mode}` voi
/// `mode` = `preview` (mac dinh) | `download`. Download bi 403 khi link co
/// `block_download`; preview van cho phep (Req 6.4).
pub async fn content(request: Request) -> laravel::Result<Response> {
    let body = validate::body(&request).await;
    let Some(token) = validate::as_str(&body, "token") else {
        return Ok(invalid_link());
    };
    let Some(resolved) = ShareLinkService::resolve(token).await? else {
        return Ok(invalid_link());
    };
    let download = match validate::as_str(&body, "mode").unwrap_or("preview") {
        "preview" => false,
        "download" => true,
        _ => return Ok(respond::bad_request(messages::in_list("mode"))),
    };

    let file_id = match resolved.kind {
        ShareableKind::File => resolved.link.shareable_id,
        ShareableKind::Folder => match validate::as_u64(&body, "file_id") {
            Some(id) => id,
            None => return Ok(respond::bad_request(messages::required("file_id"))),
        },
    };
    let Some(file) = File::find_alive(file_id).await? else {
        return Ok(invalid_link());
    };
    if resolved.kind == ShareableKind::Folder && !folder_in_subtree(resolved.link.shareable_id, file.folder_id).await? {
        return Ok(invalid_link());
    }
    if !resolved.access.read {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    if download && !resolved.access.download {
        return Ok(respond::forbidden("Liên kết này không cho phép tải xuống."));
    }
    if download {
        ActivityLogService::record(
            None,
            ACTION_DOWNLOADED,
            ShareableKind::File,
            file.id,
            Some(json!({ "via": "share_link", "share_link_id": resolved.link.id })),
        )
        .await;
    }

    let Some(path) = file.path.clone() else {
        return Ok(invalid_link());
    };
    // File kieu link: `path` la URL ngoai, khong co noi dung de stream.
    if file.file_type == "link" {
        return Ok(respond::ok(json!({ "url": path })));
    }
    let disk = match file_disk::disk_for(file.disk_id).await {
        Ok(disk) => disk,
        Err(err) => return file_disk::reject(err),
    };
    if !disk.exists(&path).await? {
        return Ok(invalid_link());
    }
    let mime = disk
        .mime_type(&path)
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| "application/octet-stream".to_string());
    let filename = file
        .name
        .clone()
        .unwrap_or_else(|| path.rsplit('/').next().unwrap_or(&path).to_string())
        .replace(['"', '\r', '\n'], "_");
    let disposition = if download { "attachment" } else { "inline" };
    let mut stream = disk.read_stream(&path).await?;
    let streamed = Streamed::channel(async move |sender| {
        while let Some(chunk) = stream.stream.try_next().await? {
            sender.send(chunk).await?;
        }
        Ok(())
    })
    .content_type(mime)
    .with_header("content-disposition", format!("{disposition}; filename=\"{filename}\""));
    Ok(streamed.into_response())
}
