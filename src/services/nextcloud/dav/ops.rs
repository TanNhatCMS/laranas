//! Các thao tác WebDAV còn lại trên collection `files`: `DELETE`, `MOVE`, `COPY` và
//! `PROPPATCH` (docs/spec-nextcloud-compat.md NC-8…NC-10). Mọi ghi chép đi qua đúng
//! dịch vụ của LaraNAS để nhật ký hoạt động, `changes`, phiên bản và quota không lệch
//! so với đường web/API.

use laravel::db::{self, Driver};
use laravel::http::{Request, Response, StatusCode};
use laravel::model::create;
use laravel::prelude::*;
use serde_json::json;

use super::access::Access;
use super::paths::{self, Parent, Target};
use super::xml::{DavResponse, NS_OC, PropValue, multistatus};
use crate::config::UploadConfig;
use crate::jobs::{ContentIndexJob, ThumbnailJob};
use crate::models::{File, Folder, User};
use crate::services::activity_log::{
    ACTION_CREATED, ACTION_DELETED, ACTION_MOVED, ACTION_RENAMED, ACTION_UPDATED, ActivityLogService,
};
use crate::services::changes::{ChangeAction, Changes};
use crate::services::drive_views::DriveViews;
use crate::services::file_disk;
use crate::services::file_versions::{FileVersionService, VersionError};
use crate::services::messages;
use crate::services::nextcloud::errors::CompatError;
use crate::services::quota::QuotaService;
use crate::services::share_links::ShareableKind;
use crate::services::shared_drives::SharedDriveService;
use crate::services::storage::StorageError;
use crate::services::{sync_commits, upload_sessions};

/// `DELETE` (NC-8): đưa mục vào thùng rác đúng logic của API hiện có. 204.
pub async fn destroy(access: &Access, target: Target) -> laravel::Result<Response> {
    let user = &access.user;
    match target {
        Target::Root => Err(CompatError::Forbidden("Không thể xóa thư mục gốc.".to_string()).into()),
        Target::Folder(mut folder) => {
            if !access.may(folder.id, |perms| perms.delete) {
                return Err(CompatError::Forbidden(messages::permission_denied()).into());
            }
            folder.soft_delete().await?;
            folder.delete_children().await?;
            ActivityLogService::record_folder(user, ACTION_DELETED, folder.id, None).await;
            Changes::record_folder(Some(user.id), ChangeAction::Trashed, &folder, None).await?;
            Ok(no_content())
        }
        Target::File(file) => {
            if !access.may(file.folder_id, |perms| perms.delete) {
                return Err(CompatError::Forbidden(messages::permission_denied()).into());
            }
            trash_file(user, file).await?;
            Ok(no_content())
        }
    }
}

/// `MOVE` (NC-9): đổi tên hoặc di chuyển file/thư mục qua `QuotaService`.
pub async fn move_item(
    request: &Request,
    access: &Access,
    target: Target,
    segments: &[String],
    owner: &str,
) -> laravel::Result<Response> {
    let dest = destination(request, access, owner).await?;
    if dest.segments == segments {
        return Err(CompatError::Conflict("Đích trùng với nguồn.".to_string()).into());
    }
    let overwrite = overwrite(request);
    if dest.folder.is_some() {
        return Err(CompatError::Conflict("Đích đã có thư mục cùng tên.".to_string()).into());
    }
    match target {
        Target::Root => Err(CompatError::Forbidden("Không thể di chuyển thư mục gốc.".to_string()).into()),
        Target::Folder(folder) => {
            if dest.file.is_some() {
                return Err(CompatError::Conflict("Không thể ghi đè file bằng thư mục.".to_string()).into());
            }
            if !allowed(access, folder.id, dest.parent.id) {
                return Err(CompatError::Forbidden(messages::permission_denied()).into());
            }
            move_folder(access, folder, &dest).await
        }
        Target::File(file) => {
            if !allowed(access, file.folder_id, dest.parent.id) {
                return Err(CompatError::Forbidden(messages::permission_denied()).into());
            }
            match dest.file {
                Some(_) if !overwrite => Err(CompatError::PreconditionFailed.into()),
                Some(existing) => {
                    // MOVE ghi đè: nội dung nguồn thành nội dung mới của đích, nguồn rời đi.
                    let replaced = overwrite_file(access, &file, existing).await?;
                    trash_file(&access.user, file).await?;
                    Ok(file_response(replaced, StatusCode::NO_CONTENT))
                }
                None => {
                    move_file(access, &file, &dest).await?;
                    let moved = File::find_alive(file.id).await?.ok_or_else(paths::not_found)?;
                    Ok(file_response(moved, StatusCode::CREATED))
                }
            }
        }
    }
}

/// `COPY` (NC-9): sao chép nội dung file thành file mới; ghi đè đích đã có bằng
/// `FileVersionService::replace` (204).
pub async fn copy_item(request: &Request, access: &Access, target: Target, owner: &str) -> laravel::Result<Response> {
    let dest = destination(request, access, owner).await?;
    if dest.folder.is_some() {
        return Err(CompatError::Conflict("Đích đã có thư mục cùng tên.".to_string()).into());
    }
    let overwrite = overwrite(request);
    match target {
        Target::File(file) => {
            if !access.may(file.folder_id, |perms| perms.read) {
                return Err(CompatError::Forbidden(messages::permission_denied()).into());
            }
            if !access.may(dest.parent.id, |perms| perms.create) {
                return Err(CompatError::Forbidden(messages::permission_denied()).into());
            }
            match dest.file {
                Some(_) if !overwrite => Err(CompatError::PreconditionFailed.into()),
                Some(existing) => overwrite_file(access, &file, existing)
                    .await
                    .map(|file| file_response(file, StatusCode::NO_CONTENT)),
                None => copy_new(access, &file, &dest)
                    .await
                    .map(|file| file_response(file, StatusCode::CREATED)),
            }
        }
        // Sao chép thư mục (cả gốc DAV) chưa hỗ trợ ở giai đoạn này.
        _ => Err(CompatError::Forbidden("Chưa hỗ trợ sao chép thư mục.".to_string()).into()),
    }
}

/// `PROPPATCH` (NC-10): chỉ `oc:favorite` được chấp nhận — set `1` thêm sao, set khác
/// hoặc remove bỏ sao (`DriveViews::star/unstar`). Property khác rơi vào propstat 404.
pub async fn favorite(
    request: &Request,
    access: &Access,
    target: &Target,
    segments: &[String],
    is_folder: bool,
) -> laravel::Result<Response> {
    let patch = super::xml::parse_proppatch(request.content().map_or(&[], |bytes| bytes.as_ref()))?;
    // Gốc DAV là collection ảo, không gắn sao được.
    let subject = match target {
        Target::File(file) => Some((ShareableKind::File, file.id)),
        Target::Folder(folder) => Some((ShareableKind::Folder, folder.id)),
        Target::Root => None,
    };
    let mut response = DavResponse {
        href: super::HrefBase {
            origin: request.origin(),
            login: access.user.username.clone(),
        }
        .files(segments, is_folder),
        ..Default::default()
    };
    for (prop, value) in patch.set {
        if prop.ns == NS_OC && prop.name == "favorite" {
            match subject {
                Some((kind, id)) if value == "1" => DriveViews::star(access.user.id, kind, id).await?,
                Some((kind, id)) => DriveViews::unstar(access.user.id, kind, id).await?,
                None => {}
            }
            response.found.push((prop, PropValue::Empty));
        } else {
            response.missing.push(prop);
        }
    }
    for prop in patch.remove {
        if prop.ns == NS_OC
            && prop.name == "favorite"
            && let Some((kind, id)) = subject
        {
            DriveViews::unstar(access.user.id, kind, id).await?;
            response.found.push((prop, PropValue::Empty));
        } else {
            response.missing.push(prop);
        }
    }
    Ok(super::files::multistatus_response(multistatus(&[response])))
}

/// Đích của `MOVE`/`COPY` từ header `Destination`.
struct Destination {
    /// Các đoạn path của đích (đã giải mã, sau `files/{user}`), để chặn MOVE đích == nguồn.
    segments: Vec<String>,
    /// Thư mục cha của đích.
    parent: Folder,
    /// Tên mới ở đích.
    name: String,
    /// File đang sống chiếm tên ở đích (không tính `link`).
    file: Option<File>,
    /// Thư mục đang sống chiếm tên ở đích.
    folder: Option<Folder>,
}

async fn destination(request: &Request, access: &Access, owner: &str) -> laravel::Result<Destination> {
    let value = request
        .header("destination")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| CompatError::BadRequest("Thiếu header Destination.".to_string()))?;
    let path = if let Some(rest) = value.strip_prefix('/') {
        rest.to_string()
    } else {
        url::Url::parse(value)
            .map_err(|_| CompatError::BadRequest("Header Destination không hợp lệ.".to_string()))?
            .path()
            .trim_start_matches('/')
            .to_string()
    };
    // Header đi qua tay nên percent-encoding do mình giải.
    let segments: Vec<String> = path
        .split('/')
        .filter(|part| !part.is_empty())
        .map(paths::percent_decode)
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| CompatError::BadRequest("Header Destination mã hóa sai.".to_string()))?;
    if segments.len() < 4 || segments[..3] != ["remote.php", "dav", "files"] || segments[3] != owner {
        return Err(CompatError::Forbidden("Đích phải nằm dưới files của tài khoản đang gọi.".to_string()).into());
    }
    let rest = segments[4..].to_vec();
    if rest.is_empty() {
        return Err(CompatError::BadRequest("Đích là gốc files, không hợp lệ.".to_string()).into());
    }
    let (parent, name) = match paths::resolve_parent(access, &rest).await {
        Ok(pair) => pair,
        Err(err) if err.status() == 404 => {
            return Err(CompatError::Conflict("Thư mục cha của đích không tồn tại.".to_string()).into());
        }
        Err(err) => return Err(err),
    };
    let parent = match parent {
        Parent::Folder(folder) => folder,
        // Gốc DAV: admin đưa mục về `Home`; member không có thư mục đích thật ở gốc.
        Parent::Root => paths::home(access).await?,
    };
    let folder = paths::child_folder(&parent, &name).await?;
    let file = paths::child_file(&parent, &name).await?;
    // Tên đích có thể bị một file `link` giữ (không hiện trong DAV nhưng vẫn chiếm unique
    // `(folder_id, name)`) — trả 409 thay vì để lỗi DB thành 500.
    if folder.is_none() && file.is_none() {
        let holder = File::query()
            .filter(
                File::folder_id.eq(parent.id)
                    & File::name.eq(name.as_str())
                    & File::deleted_at.is_null()
                    & File::file_type.eq("link"),
            )
            .count()
            .await?;
        if holder > 0 {
            return Err(CompatError::Conflict("Tên này đã được dùng bởi một liên kết.".to_string()).into());
        }
    }
    Ok(Destination {
        segments: rest,
        parent,
        name,
        file,
        folder,
    })
}

fn overwrite(request: &Request) -> bool {
    !matches!(request.header("overwrite").map(str::trim), Some("F" | "f"))
}

/// `update` ở nguồn, `create` ở đích (NC-9).
fn allowed(access: &Access, source_folder: u64, dest_folder: u64) -> bool {
    access.may(source_folder, |perms| perms.update) && access.may(dest_folder, |perms| perms.create)
}

fn no_content() -> Response {
    "".with_status(StatusCode::NO_CONTENT)
}

fn file_response(file: File, status: StatusCode) -> Response {
    let etag = format!("\"{}v{}\"", file.id, file.version);
    "".with_status(status)
        .with_header("etag", etag.clone())
        .with_header("oc-file-id", file.id.to_string())
        .with_header("oc-etag", etag)
}

/// Đưa một file vào thùng rác: tăng `version`, soft-delete, nhật ký và `changes` —
/// cùng chuỗi của `POST /api/v1/file/delete`. Chạy được trong transaction đang mở.
async fn trash_file(user: &User, mut file: File) -> laravel::Result<()> {
    match Changes::claim_file(file.id, None).await? {
        Ok(version) => file.version = version,
        Err(_) => return Err(CompatError::PreconditionFailed.into()),
    }
    file.soft_delete().await?;
    ActivityLogService::record_file(user, ACTION_DELETED, file.id, None).await;
    Changes::record_file(Some(user.id), ChangeAction::Trashed, file.id, file.folder_id, None).await?;
    Ok(())
}

/// Di chuyển file qua `QuotaService::move_file` trong transaction có khóa hàng file,
/// như `apply_update` của `POST /api/v1/file/update`.
async fn move_file(access: &Access, source: &File, dest: &Destination) -> laravel::Result<()> {
    let user = &access.user;
    let source_id = source.id;
    let source_folder = source.folder_id;
    let dest_folder_id = dest.parent.id;
    let dest_name = dest.name.clone();
    let old_name = source.name.clone();
    let old_folder = source.folder_id;
    let moved = db::transaction_with_attempts(3, async |_tx| {
        let Some(current) = File::query()
            .filter(File::id.eq(source_id) & File::deleted_at.is_null())
            .lock_for_update()
            .first()
            .await?
        else {
            return Ok(Err(CompatError::NotFound("Không tìm thấy mục.".to_string())));
        };
        if current.folder_id != source_folder {
            return Ok(Err(CompatError::Conflict(
                "Nguồn vừa bị thay đổi, thử lại.".to_string(),
            )));
        }
        if QuotaService::move_file(&current, dest_folder_id, &dest_name)
            .await?
            .is_some()
        {
            return Ok(Err(CompatError::InsufficientStorage));
        }
        Ok(Ok(()))
    })
    .await?;
    moved.map_err(laravel::Error::from)?;
    let file = File::find_alive(source_id).await?.ok_or_else(paths::not_found)?;
    if file.name != old_name {
        ActivityLogService::record_file(
            user,
            ACTION_RENAMED,
            file.id,
            Some(json!({ "old_name": old_name, "new_name": file.name })),
        )
        .await;
    }
    if file.folder_id != old_folder {
        ActivityLogService::record_file(
            user,
            ACTION_MOVED,
            file.id,
            Some(json!({ "from_folder_id": old_folder, "to_folder_id": file.folder_id })),
        )
        .await;
    }
    let (action, previous) = if file.folder_id != old_folder {
        (ChangeAction::Moved, Some(old_folder))
    } else {
        (ChangeAction::Renamed, None)
    };
    Changes::record_file(Some(user.id), action, file.id, file.folder_id, previous).await?;
    Ok(())
}

/// Di chuyển thư mục qua `QuotaService::move_folder_tree` trong transaction có khóa
/// đồng bộ (advisory lock) như `apply_update` của `POST /api/v1/folders/update`.
async fn move_folder(access: &Access, folder: Folder, dest: &Destination) -> laravel::Result<Response> {
    let user = &access.user;
    let old_parent = folder.folder_id;
    let outcome = db::transaction_with_attempts(3, async |tx| {
        // Tuần tự hóa việc chuyển thư mục: hai lần chuyển chéo nhau có thể tạo vòng.
        if tx.driver() == Driver::Postgres {
            db::query!("SELECT pg_advisory_xact_lock(5494490482400085326)")
                .select()
                .await?;
        }
        if QuotaService::tree_folder_ids(folder.id)
            .await?
            .contains(&dest.parent.id)
        {
            return Ok(Err(CompatError::Conflict(
                "Không thể di chuyển thư mục vào bên trong chính nó.".to_string(),
            )));
        }
        if SharedDriveService::tree_holds_drive_root(folder.id).await? {
            return Ok(Err(CompatError::Forbidden(
                "Không thể di chuyển gốc của một drive dùng chung.".to_string(),
            )));
        }
        if QuotaService::move_folder_tree(folder.id, dest.parent.id, &dest.name)
            .await?
            .is_some()
        {
            return Ok(Err(CompatError::InsufficientStorage));
        }
        // Thư mục chuyển đi kế thừa thành viên của cha mới, như đường web.
        if let Some(old_id) = old_parent
            && let Some(old) = Folder::find_with_trashed(old_id).await?
        {
            folder.drop_inherited_roles(&old, user).await?;
        }
        folder.assign_role_after_create(&dest.parent).await?;
        Ok(Ok(()))
    })
    .await?;
    outcome.map_err(laravel::Error::from)?;
    let moved = Folder::find_alive(folder.id).await?.ok_or_else(paths::not_found)?;
    ActivityLogService::record_folder(user, ACTION_MOVED, moved.id, None).await;
    Changes::record_folder(Some(user.id), ChangeAction::Moved, &moved, old_parent).await?;
    Ok(no_content())
}

/// Ghi đè file ở đích bằng nội dung của nguồn qua `FileVersionService::replace` —
/// cùng đường của `PUT` ghi đè (T1.8); nội dung nguồn đọc trực tiếp từ object của nó.
async fn overwrite_file(access: &Access, source: &File, dest: File) -> laravel::Result<File> {
    let user = &access.user;
    let limit = laravel::config().section::<UploadConfig>().max_file_versions;
    if source.size > sync_commits::REPLACE_MAX_BYTES {
        return Err(CompatError::TooLarge("Nội dung nguồn vượt quá giới hạn ghi đè 64 MiB.".to_string()).into());
    }
    if let Err(err) = file_disk::ensure_online(source).await {
        return Err(storage_error(err));
    }
    let path = source
        .path
        .clone()
        .ok_or_else(|| CompatError::NotFound("Không tìm thấy mục.".to_string()))?;
    let bytes = file_disk::get(source.disk_id, &path).await.map_err(storage_error)?;
    // Future của `replace` to (đọc cả bản cũ vào bộ nhớ): chạy trên task riêng như
    // `write::store_bytes`, không thì tràn stack 2 MiB của thread test/request.
    let actor_id = user.id;
    let dest_id = dest.id;
    let dest_folder = dest.folder_id;
    let replaced =
        laravel::task::spawn(async move { FileVersionService::replace(&dest, bytes, actor_id, limit).await })
            .await
            .map_err(|err| laravel::Error::msg(format!("tác vụ ghi đè trên task riêng bị panic: {err}")))?
            .map_err(|err| match err {
                VersionError::QuotaExceeded(_) => CompatError::InsufficientStorage.into(),
                VersionError::Storage(err) => storage_error(err),
                VersionError::NotFound | VersionError::NoContent => {
                    CompatError::NotFound("Không tìm thấy mục.".to_string()).into()
                }
                VersionError::Db(err) => err,
                VersionError::HashMismatch => laravel::Error::msg("bản ghi phiên bản không còn khớp nội dung"),
            })?;
    // Ghi đè thành công: nhật ký + `changes` như PUT ghi đè của T1.8.
    ActivityLogService::record_file(user, ACTION_UPDATED, dest_id, None).await;
    Changes::record_file(Some(user.id), ChangeAction::Updated, dest_id, dest_folder, None).await?;
    Ok(replaced)
}

/// Tạo file mới ở đích: sao chép object của nguồn sang đĩa đích rồi tạo hàng `files`
/// như `UploadSessionService::complete_create`.
async fn copy_new(access: &Access, source: &File, dest: &Destination) -> laravel::Result<File> {
    let user = &access.user;
    let folder_id = dest.parent.id;
    let name = dest.name.clone();
    if QuotaService::check_upload_in(user.id, folder_id, source.size)
        .await?
        .is_some()
    {
        return Err(CompatError::InsufficientStorage.into());
    }
    if let Err(err) = file_disk::ensure_online(source).await {
        return Err(storage_error(err));
    }
    let path = source
        .path
        .clone()
        .ok_or_else(|| CompatError::NotFound("Không tìm thấy mục.".to_string()))?;
    let target = file_disk::choose_target(folder_id, source.size as u64, &name)
        .await
        .map_err(storage_error)?;
    let source_disk = file_disk::disk_for(source.disk_id).await.map_err(storage_error)?;
    let object_path = format!("files/{}", target.stored_name);
    let source_stream = source_disk.read_stream(&path).await?;
    target.disk.write_stream(&object_path, source_stream.stream).await?;
    let size = source.size;
    let file_type = upload_sessions::file_type_for_name(&name).to_string();
    let disk_id = target.disk_id;
    let stored_path = object_path.clone();
    let created = db::transaction(async |_tx| {
        QuotaService::adjust_in(user.id, folder_id, size).await?;
        let file: File = create!(File {
            name: Some(name),
            path: Some(stored_path),
            file_type,
            size,
            folder_id,
            user_id: user.id,
            disk_id,
        })
        .await?;
        Ok(file)
    })
    .await;
    match created {
        Ok(file) => {
            if file.file_type == "image" {
                ThumbnailJob::queue_for(file.id).await;
            }
            ContentIndexJob::queue_for(file.id).await;
            ActivityLogService::record_file(user, ACTION_CREATED, file.id, None).await;
            Changes::record_file(Some(user.id), ChangeAction::Created, file.id, file.folder_id, None).await?;
            Ok(file)
        }
        Err(err) => {
            // Không để object mồ côi khi thêm hàng thất bại.
            if let Err(cleanup) = file_disk::delete(disk_id, &object_path).await {
                tracing::warn!(path = object_path.as_str(), error = %cleanup, "could not delete copied object after failure");
            }
            Err(err)
        }
    }
}

/// Lỗi storage của các thao tác DAV: client chỉ cần biết là chưa làm được ngay.
fn storage_error(err: StorageError) -> laravel::Error {
    match err {
        StorageError::Other(inner) => inner,
        _ => laravel::Error::new(503, CompatError::ServiceUnavailable),
    }
}
