//! Ghi dữ liệu qua WebDAV: `MKCOL` tạo thư mục (NC-6) và `PUT` tải lên (NC-7).
//!
//! Nguyên tắc: không có đường ghi thứ hai. Thư mục mới đi qua đúng các bước của
//! `POST /api/v1/folders/create`; file mới đi qua `UploadSessionService` (init → put_part →
//! complete) rồi hậu kỳ như `POST /api/v1/upload/complete`; ghi đè đi qua
//! `FileVersionService::replace`. Nhờ vậy nhật ký, `changes`, `file_versions`, quota,
//! thumbnail và chỉ mục nội dung luôn khớp với đường web/API.
//!
//! Cha của mục mới được đi từng đoạn (xem [walk_chain]) thay vì gọi `paths::resolve_parent`,
//! vì `PUT`/`MKCOL` phải trả 409 khi một đoạn cha *thiếu* (RFC 4918 §9.3.1, §9.7.1) nhưng
//! vẫn 404 khi đoạn đó *tồn tại mà user không đọc được* (§6: không lộ sự tồn tại).

use std::collections::{HashMap, HashSet};

use laravel::db::{self, col, values};
use laravel::http::{IntoResponse, Request, Response, StatusCode};
use laravel::model::create;
use laravel::storage::Bytes;
use laravel::time::Timestamp;

use crate::config::UploadConfig;
use crate::jobs::{ContentIndexJob, ThumbnailJob};
use crate::models::{File, Folder, User};
use crate::services::activity_log::{ACTION_CREATED, ACTION_UPDATED, ActivityLogService};
use crate::services::changes::{ChangeAction, Changes};
use crate::services::file_disk;
use crate::services::file_versions::{FileVersionService, VersionError};
use crate::services::nextcloud::{INSTANCE_ID, errors::CompatError};
use crate::services::quota::QuotaService;
use crate::services::storage::StorageError;
use crate::services::sync_commits::REPLACE_MAX_BYTES;
use crate::services::upload_paths::ensure_subfolders;
use crate::services::upload_sessions::{Completed, UploadError, UploadSessionService, file_type_for_name};

use super::access::Access;
use super::paths::{self, Parent};
use super::props::{Item, Listing};
use super::xml::{self, NS_OC, PropValue};

/// `MKCOL` (NC-6): tạo folder con bằng đúng logic `POST /api/v1/folders/create` (tên duy nhất,
/// kế thừa quyền và vai trò, nhật ký, `changes`). 201 khi tạo; 405 nếu tên đã có; 409 nếu thư
/// mục cha không tồn tại; 403 nếu thiếu quyền `create`.
pub async fn mkcol(user: &User, segments: &[String], _request: &Request) -> laravel::Result<Response> {
    let access = Access::load(user).await?;
    // Gốc DAV là một collection có sẵn: MKCOL không tên không tạo được gì ở đó.
    let Some((name, chain)) = segments.split_last() else {
        return Err(CompatError::MethodNotAllowed.into());
    };
    if !paths::is_valid_name(name) {
        return Err(CompatError::BadRequest("Tên mục không hợp lệ.".to_string()).into());
    }
    let (parent, missing) = match walk_chain(&access, chain).await? {
        Chain::Reached { parent, missing } => (parent, missing),
        Chain::Hidden => return Err(paths::not_found().into()),
        Chain::BlockedByFile => return Err(CompatError::Conflict("Thư mục cha không tồn tại.".to_string()).into()),
    };
    if !missing.is_empty() {
        return Err(CompatError::Conflict("Thư mục cha không tồn tại.".to_string()).into());
    }
    let parent_folder = parent_folder(&access, &parent).await?;
    if !access.may(parent_folder.id, |perms| perms.create) {
        return Err(CompatError::Forbidden("Thiếu quyền tạo trong thư mục này.".to_string()).into());
    }
    // Tên đã có (cả file, vì file và thư mục dùng chung không gian tên của DAV): 405 như
    // Sabre/DAV trả cho MKCOL vào một tên đã tồn tại.
    if alive_folder(parent_folder.id, name).await?.is_some() || blocking_file(parent_folder.id, name).await?.is_some() {
        return Err(CompatError::MethodNotAllowed.into());
    }
    // Unique `(folder_id, name)` của bảng `folders` tính cả hàng đã xóa mềm: chặn trước để
    // thành 409 rõ ràng thay vì lỗi 500 của lệnh INSERT.
    if trashed_folder(parent_folder.id, name).await?.is_some() {
        return Err(CompatError::Conflict(
            "Tên này đã có trong thùng rác. Hãy khôi phục hoặc xóa vĩnh viễn mục cũ rồi thử lại.".to_string(),
        )
        .into());
    }

    let permission = if access.is_admin {
        "create,read,update,delete".to_string()
    } else {
        parent_folder.permission.clone()
    };
    let folder: Folder = create!(Folder {
        name: name.to_string(),
        folder_id: parent_folder.id,
        permission: permission,
    })
    .await?;
    folder.grant_author(user).await?;
    ActivityLogService::record_folder(user, ACTION_CREATED, folder.id, None).await;
    Changes::record_folder(Some(user.id), ChangeAction::Created, &folder, None).await?;

    Ok(""
        .with_status(StatusCode::CREATED)
        .with_header("OC-FileId", dav_file_id(folder.id)))
}

/// `PUT` (NC-7): file mới → 201 qua `UploadSessionService` kèm hậu kỳ của `uploads::complete`;
/// file đã có → ghi đè có phiên bản, cần `update`, trả 204; `If-Match` lệch → 412;
/// `X-NC-WebDAV-Auto-Mkcol: 1` → tạo các thư mục cha còn thiếu; `X-OC-Mtime`/`X-OC-Ctime` đặt
/// `updated_at`/`created_at` và được nhận `…: accepted`; thân rỗng là file rỗng hợp lệ;
/// `OC-Total-Length` lệch → 400; hết dung lượng → 507; ghi đè trên 64 MiB → 413.
pub async fn put(user: &User, segments: &[String], request: &Request) -> laravel::Result<Response> {
    let access = Access::load(user).await?;
    let body = request.content().cloned().unwrap_or_default();
    // Kiểm header trước khi ghi bất cứ thứ gì: mtime/ctime sai hay OC-Total-Length lệch là 400.
    let mtime = oc_time(request, "x-oc-mtime")?;
    let ctime = oc_time(request, "x-oc-ctime")?;
    declared_length(request, body.len())?;
    let Some((name, chain)) = segments.split_last() else {
        return Err(CompatError::BadRequest("Thiếu tên của mục.".to_string()).into());
    };
    if !paths::is_valid_name(name) {
        return Err(CompatError::BadRequest("Tên mục không hợp lệ.".to_string()).into());
    }

    // File được chia sẻ thẳng nằm ở gốc: ghi đè được khi có quyền sửa, còn tạo mới ở gốc thì không.
    if chain.is_empty()
        && let Some(shared) = access.root_files().await?.into_iter().find(|entry| entry.name == *name)
    {
        if !access.may_file(&shared.file, |perms| perms.update) {
            return Err(CompatError::Forbidden("Thiếu quyền sửa file này.".to_string()).into());
        }
        let (file, replaced) = overwrite(user, request, &shared.file, &body).await?;
        return finish_write(access, file, replaced, mtime, ctime).await;
    }

    let (parent, missing) = match walk_chain(&access, chain).await? {
        Chain::Reached { parent, missing } => (parent, missing),
        Chain::Hidden => return Err(paths::not_found().into()),
        Chain::BlockedByFile => return Err(CompatError::Conflict("Thư mục cha không tồn tại.".to_string()).into()),
    };
    let folder = match missing.is_empty() {
        true => parent_folder(&access, &parent).await?,
        // Client từ phiên bản server 32 trở lên tự tạo thư mục cha; với 31 nó xin phép bằng
        // header này (giống plugin `UploadAutoMkcolPlugin` của server Nextcloud). Đoạn thiếu mà
        // không có header là 409, bất kể user có quyền tạo ở gốc hay không.
        false => {
            if !auto_mkcol(request) {
                return Err(CompatError::Conflict("Thư mục cha không tồn tại.".to_string()).into());
            }
            let base = parent_folder(&access, &parent).await?;
            create_missing_folders(&access, base, missing).await?
        }
    };

    let named = named_file(folder.id, name).await?;
    let (file, replaced) = match named {
        // File `link` không hiện trong DAV nhưng vẫn chiếm unique `(folder_id, name)`.
        Some(file) if file.file_type == "link" => {
            return Err(CompatError::Conflict(
                "Tên này đang được giữ bởi một mục không hiển thị qua WebDAV.".to_string(),
            )
            .into());
        }
        Some(file) => {
            if !access.may(folder.id, |perms| perms.create) || !access.may(folder.id, |perms| perms.update) {
                return Err(CompatError::Forbidden("Thiếu quyền sửa trong thư mục này.".to_string()).into());
            }
            overwrite(user, request, &file, &body).await?
        }
        None => {
            // `If-Match` với mục chưa có: không có biểu diễn hiện tại nào để khớp (RFC 9110
            // §13.1.1) → 412, không ghi gì.
            if request.header("if-match").is_some() {
                return Err(CompatError::PreconditionFailed.into());
            }
            if alive_folder(folder.id, name).await?.is_some() {
                return Err(CompatError::Conflict("Không thể ghi lên một thư mục.".to_string()).into());
            }
            if !access.may(folder.id, |perms| perms.create) {
                return Err(CompatError::Forbidden("Thiếu quyền tạo trong thư mục này.".to_string()).into());
            }
            if trashed_file(folder.id, name).await?.is_some() {
                return Err(CompatError::Conflict(
                    "Tên này đã có trong thùng rác. Hãy khôi phục hoặc xóa vĩnh viễn mục cũ rồi thử lại.".to_string(),
                )
                .into());
            }
            create_file(user.id, folder.id, name, &body).await?
        }
    };

    finish_write(access, file, replaced, mtime, ctime).await
}

/// Mốc thời gian client gửi, nhật ký và phản hồi sau khi nội dung đã ghi xong.
async fn finish_write(
    access: Access,
    file: File,
    replaced: bool,
    mtime: Option<Timestamp>,
    ctime: Option<Timestamp>,
) -> laravel::Result<Response> {
    let user = access.user.clone();
    let accepted = (mtime.is_some(), ctime.is_some());
    apply_times(file.id, mtime, ctime).await?;
    record_write(&user, &file, replaced).await?;
    let file = File::find_alive(file.id).await?.ok_or_else(paths::not_found)?;
    let permissions = dav_permissions(access, &file);
    Ok(written_response(&file, replaced, accepted.0, accepted.1, permissions))
}

// ----------------------------------------------------------------- đi theo path

/// Kết quả đi theo chuỗi thư mục cha của một path.
enum Chain {
    /// Đi được tới `parent`; `missing` là các đoạn thư mục còn thiếu sau đó (rỗng khi đã tới nơi).
    Reached { parent: Parent, missing: Vec<String> },
    /// Một đoạn tồn tại nhưng user không đọc được: 404, không lộ sự tồn tại.
    Hidden,
    /// Một file đang chiếm tên của một đoạn: không thể có thư mục ở đó (409).
    BlockedByFile,
}

/// Bước đi qua một đoạn path.
enum Step {
    Enter(Folder),
    Hidden,
    BlockedByFile,
    Missing,
}

/// Đi từ gốc DAV qua các đoạn `chain`, dừng ở thư mục sâu nhất đọc được. Khác `paths::resolve`
/// (gộp "thiếu" và "ẩn" thành một 404): chỗ ghi phải trả 409 cho đoạn thiếu và giữ 404 cho
/// đoạn ẩn, nên đi từng đoạn để phân biệt hai trường hợp.
async fn walk_chain(access: &Access, chain: &[String]) -> laravel::Result<Chain> {
    let mut current = Parent::Root;
    for (index, segment) in chain.iter().enumerate() {
        match child_at(access, &current, segment).await? {
            Step::Enter(folder) => current = Parent::Folder(folder),
            Step::Hidden => return Ok(Chain::Hidden),
            Step::BlockedByFile => return Ok(Chain::BlockedByFile),
            Step::Missing => {
                return Ok(Chain::Reached {
                    parent: current,
                    missing: chain[index..].to_vec(),
                });
            }
        }
    }
    Ok(Chain::Reached {
        parent: current,
        missing: Vec::new(),
    })
}

/// Đoạn `segment` ngay dưới `parent` là thư mục gì.
async fn child_at(access: &Access, parent: &Parent, segment: &str) -> laravel::Result<Step> {
    match parent {
        Parent::Root => {
            let entries = access.root_entries().await?;
            if let Some(entry) = entries.iter().find(|entry| entry.name == segment) {
                return Ok(Step::Enter(entry.folder.clone()));
            }
            if access.root_files().await?.iter().any(|entry| entry.name == segment) {
                return Ok(Step::BlockedByFile);
            }
            if access.is_admin {
                // Gốc của admin là đủ con của Home: không có gì ẩn, chỉ là thiếu.
                return Ok(Step::Missing);
            }
            if let Some(home) = Folder::home().await?
                && alive_folder(home.id, segment).await?.is_some()
            {
                // Folder sống ở tầng gốc nhưng user không có vai trò: ẩn, không phải thiếu.
                return Ok(Step::Hidden);
            }
            Ok(Step::Missing)
        }
        Parent::Folder(folder) => {
            if let Some(child) = alive_folder(folder.id, segment).await? {
                return Ok(if access.can_enter(&child) {
                    Step::Enter(child)
                } else {
                    Step::Hidden
                });
            }
            if blocking_file(folder.id, segment).await?.is_some() {
                return Ok(Step::BlockedByFile);
            }
            Ok(Step::Missing)
        }
    }
}

/// Folder thật đứng sau `Parent`: gốc DAV là `Home`, và member không tạo được ở gốc (`paths::home`
/// trả 403 sẵn).
async fn parent_folder(access: &Access, parent: &Parent) -> laravel::Result<Folder> {
    match parent {
        Parent::Root => paths::home(access).await,
        Parent::Folder(folder) => Ok(folder.clone()),
    }
}

// ----------------------------------------------------------------- auto-MKCOL

/// Auto-MKCOL: tạo chuỗi thư mục còn thiếu dưới `folder` (qua `ensure_subfolders`, đúng đường
/// `upload/init` với `relative_path`) rồi ghi nhật ký và `changes` cho từng thư mục mới —
/// delta-sync của client phải thấy chúng xuất hiện ngay cả khi chưa PROPFIND lại thư mục cha.
async fn create_missing_folders(access: &Access, folder: Folder, missing: Vec<String>) -> laravel::Result<Folder> {
    if !access.may(folder.id, |perms| perms.create) {
        return Err(CompatError::Forbidden("Thiếu quyền tạo trong thư mục này.".to_string()).into());
    }
    check_missing_names(folder.id, &missing).await?;
    let user = &access.user;
    let leaf = ensure_subfolders(user, folder.id, &missing)
        .await
        .map_err(upload_error)?;
    let mut current = folder.id;
    for segment in &missing {
        let folder = alive_folder(current, segment)
            .await?
            .ok_or_else(|| laravel::Error::msg("thư mục vừa tạo không tìm thấy được"))?;
        ActivityLogService::record_folder(user, ACTION_CREATED, folder.id, None).await;
        Changes::record_folder(Some(user.id), ChangeAction::Created, &folder, None).await?;
        current = folder.id;
    }
    Folder::find_alive(leaf).await?.ok_or_else(|| paths::not_found().into())
}

/// Đoạn còn thiếu không được bị một file sống chiếm tên (không tạo được thư mục cạnh file cùng
/// tên) hay bị một thư mục trong thùng rác giữ (unique `(folder_id, name)` tính cả hàng đã xóa
/// mềm). Chỉ kiểm được tầng đầu: id các tầng sau chỉ có sau khi `ensure_subfolders` tạo xong.
async fn check_missing_names(folder_id: u64, missing: &[String]) -> laravel::Result<()> {
    let Some(first) = missing.first() else {
        return Ok(());
    };
    if blocking_file(folder_id, first).await?.is_some() {
        return Err(CompatError::Conflict(format!("Không tạo được thư mục `{first}` cạnh một file cùng tên.")).into());
    }
    if trashed_folder(folder_id, first).await?.is_some() {
        return Err(CompatError::Conflict(format!(
            "Tên `{first}` đã có trong thùng rác. Hãy khôi phục hoặc xóa vĩnh viễn mục cũ rồi thử lại."
        ))
        .into());
    }
    Ok(())
}

// ----------------------------------------------------------------- ghi nội dung

/// Tạo file mới: thân rỗng đi đường riêng (`UploadSessionService::init` từ chối kích thước 0),
/// còn lại qua phiên upload chia mảnh như đường web. Trả `(file, replaced=false)`.
async fn create_file(user_id: u64, folder_id: u64, name: &str, body: &Bytes) -> laravel::Result<(File, bool)> {
    if body.is_empty() {
        let file = create_empty_file(user_id, folder_id, name).await?;
        return Ok((file, false));
    }
    store_bytes(user_id, folder_id, name, body).await
}

/// Ghi nội dung (từ 1 byte) qua `UploadSessionService` như đường upload chia mảnh của web:
/// init → put_part cho từng phần `part_size` → complete; service tự quyết định tạo mới hay ghi
/// đè có phiên bản theo tên còn trống hay không ở thời điểm complete. Trả `(file, replaced)`.
async fn store_bytes(user_id: u64, folder_id: u64, name: &str, body: &Bytes) -> laravel::Result<(File, bool)> {
    // Nguyên luồng phiên upload chạy trên một task riêng: future gộp các phần rồi ghi đè có
    // phiên bản (`complete` → `FileVersionService::replace`) quá lớn cho stack của request —
    // giống `uploads::complete` bọc `complete` bằng `on_own_task`.
    let body = body.clone();
    let name = name.to_string();
    laravel::task::spawn(async move {
        let size = body.len() as i64;
        let started = UploadSessionService::init(user_id, folder_id, &name, size, None)
            .await
            .map_err(upload_error)?;
        for index in 0..started.part_count {
            let start = (index * started.part_size) as usize;
            let end = (((index + 1) * started.part_size).min(size)) as usize;
            UploadSessionService::put_part(started.session_id, user_id, index, body.slice(start..end))
                .await
                .map_err(upload_error)?;
        }
        let completed = UploadSessionService::complete(started.session_id, user_id, versions_limit())
            .await
            .map_err(upload_error)?;
        Ok(match completed {
            Completed::Created(file) => (file, false),
            Completed::Replaced(file) => (file, true),
        })
    })
    .await
    .map_err(|err| laravel::Error::msg(format!("tác vụ trên task riêng bị panic: {err}")))?
}

/// Ghi đè file đã có: `If-Match` lệch etag hiện tại → 412 và không ghi gì; nội dung mới hoặc
/// nội dung hiện tại trên 64 MiB → 413 (giới hạn đọc vào bộ nhớ của `FileVersionService`).
async fn overwrite(user: &User, request: &Request, file: &File, body: &Bytes) -> laravel::Result<(File, bool)> {
    if let Some(raw) = request.header("if-match") {
        let etag = format!("{}v{}", file.id, file.version);
        if !etag_matches(raw, &etag) {
            return Err(CompatError::PreconditionFailed.into());
        }
    }
    if body.len() as i64 > REPLACE_MAX_BYTES {
        return Err(CompatError::TooLarge("Tập tin quá lớn để ghi đè tập tin đã có.".to_string()).into());
    }
    if file.size > REPLACE_MAX_BYTES {
        return Err(CompatError::TooLarge("Tập tin hiện tại quá lớn để ghi đè qua WebDAV.".to_string()).into());
    }
    if body.is_empty() {
        // Đường riêng của file rỗng: `FileVersionService::replace` trực tiếp, như `complete_replace`.
        let file = FileVersionService::replace(file, body.clone(), user.id, versions_limit())
            .await
            .map_err(version_error)?;
        return Ok((file, true));
    }
    let name = file.name.clone().unwrap_or_default();
    store_bytes(user.id, file.folder_id, &name, body).await
}

/// Tạo file rỗng đúng các bước của `UploadSessionService::complete_create`: chọn disk theo
/// Placement_Rule, ghi object rỗng, cộng quota (0 byte) rồi tạo hàng `files` trong cùng
/// transaction; tạo hàng thất bại thì dọn object vừa ghi.
async fn create_empty_file(user_id: u64, folder_id: u64, name: &str) -> laravel::Result<File> {
    let target = file_disk::choose_target(folder_id, 0, name)
        .await
        .map_err(storage_error)?;
    let disk_id = target.disk_id;
    let path = format!("files/{}", target.stored_name);
    file_disk::put(disk_id, &path, Bytes::new())
        .await
        .map_err(storage_error)?;

    let file_type = file_type_for_name(name).to_string();
    let stored_path = path.clone();
    let created = db::transaction(async |_tx| {
        QuotaService::adjust_in(user_id, folder_id, 0).await?;
        create!(File {
            name: Some(name.to_string()),
            path: Some(stored_path),
            file_type: file_type,
            size: 0,
            folder_id: folder_id,
            user_id: user_id,
            disk_id: disk_id,
        })
        .await
    })
    .await;
    match created {
        Ok(file) => Ok(file),
        Err(err) => {
            if let Err(cleanup) = file_disk::delete(disk_id, &path).await {
                tracing::warn!(path = path.as_str(), error = %cleanup, "could not delete an empty upload after failure");
            }
            Err(err)
        }
    }
}

/// Hậu kỳ sau khi nội dung đã ghi xong: nhật ký, `changes` (tạo mới hoặc cập nhật kèm tăng
/// `version` — etag cho optimistic lock), thumbnail cho ảnh và chỉ mục nội dung, đúng như
/// `POST /api/v1/upload/complete`.
async fn record_write(user: &User, file: &File, replaced: bool) -> laravel::Result<()> {
    let action = if replaced { ACTION_UPDATED } else { ACTION_CREATED };
    ActivityLogService::record_file(user, action, file.id, None).await;
    let change = if replaced {
        let _ = Changes::claim_file(file.id, None).await?;
        ChangeAction::Updated
    } else {
        ChangeAction::Created
    };
    Changes::record_file(Some(user.id), change, file.id, file.folder_id, None).await?;
    if file.file_type == "image" {
        ThumbnailJob::queue_for(file.id).await;
    }
    ContentIndexJob::queue_for(file.id).await;
    Ok(())
}

/// Đặt `updated_at`/`created_at` theo `X-OC-Mtime`/`X-OC-CTime` client gửi, để file giữ đúng
/// mtime gốc qua lần đồng bộ. `version` (etag) không đổi vì nội dung không đổi.
async fn apply_times(file_id: u64, mtime: Option<Timestamp>, ctime: Option<Timestamp>) -> laravel::Result<()> {
    if let Some(at) = mtime {
        db::table("files")
            .filter(col("id").eq(file_id))
            .update(values! { updated_at: at })
            .await?;
    }
    if let Some(at) = ctime {
        db::table("files")
            .filter(col("id").eq(file_id))
            .update(values! { created_at: at })
            .await?;
    }
    Ok(())
}

// ----------------------------------------------------------------- phản hồi

/// Phản hồi 201/204 kèm `ETag`, `OC-ETag`, `OC-FileId`, `X-NC-Permissions` và các mốc thời gian
/// client gửi mà server đã nhận (`X-OC-MTime: accepted`, `X-OC-CTime: accepted`).
fn written_response(file: &File, replaced: bool, mtime: bool, ctime: bool, permissions: String) -> Response {
    let etag = format!("\"{}v{}\"", file.id, file.version);
    let mut response = if replaced {
        "".with_status(StatusCode::NO_CONTENT)
    } else {
        "".with_status(StatusCode::CREATED)
    }
    .with_header("ETag", etag.clone())
    .with_header("OC-ETag", etag)
    .with_header("OC-FileId", dav_file_id(file.id))
    .with_header("X-NC-Permissions", permissions);
    if mtime {
        response = response.with_header("X-OC-MTime", "accepted");
    }
    if ctime {
        response = response.with_header("X-OC-CTime", "accepted");
    }
    response
}

/// `X-NC-Permissions` của file — dựng bằng đúng `Listing::fill` của `props.rs` để xâu
/// `oc:permissions` trên PUT luôn giống xâu trong PROPFIND (thứ tự `S R M G D N V` + `W`).
fn dav_permissions(access: Access, file: &File) -> String {
    let listing = Listing {
        access,
        stats: HashMap::new(),
        stars: HashSet::new(),
        users: HashMap::new(),
        unread: HashMap::new(),
    };
    let mut response = xml::DavResponse::default();
    listing.fill(&mut response, &Item::File(file.clone()), &None);
    response
        .found
        .into_iter()
        .find(|(name, _)| name.ns == NS_OC && name.name == "permissions")
        .and_then(|(_, value)| match value {
            PropValue::Text(text) => Some(text),
            _ => None,
        })
        .unwrap_or_default()
}

/// `OC-FileId` của server Nextcloud: id đệm 8 chữ số kèm mã instance (`DavUtil::getDavFileId`).
fn dav_file_id(id: u64) -> String {
    format!("{id:08}{INSTANCE_ID}")
}

// ----------------------------------------------------------------- header

/// Giây Unix của `X-OC-Mtime`/`X-OC-CTime`: sai dạng hoặc quá nhỏ → 400 như `MtimeSanitizer`
/// của server Nextcloud (phải là số nguyên lớn hơn một ngày), quá xa → 400 luôn; mọi lỗi này
/// được chặn trước khi ghi bất cứ thứ gì.
fn oc_time(request: &Request, name: &str) -> laravel::Result<Option<Timestamp>> {
    let Some(raw) = request.header(name) else {
        return Ok(None);
    };
    let Ok(seconds) = raw.trim().parse::<i64>() else {
        return Err(CompatError::BadRequest(format!("{name} phải là số giây Unix, nhận được {raw:?}.")).into());
    };
    if seconds <= 24 * 60 * 60 {
        return Err(CompatError::BadRequest(format!(
            "{name} phải là số giây Unix lớn hơn một ngày, nhận được {seconds}."
        ))
        .into());
    }
    Timestamp::from_second(seconds)
        .map(Some)
        .map_err(|_| CompatError::BadRequest(format!("{name} nằm ngoài phạm vi thời gian hợp lệ.")).into())
}

/// `OC-Total-Length` (nếu có) phải bằng độ dài thân request, sai → 400 (NC-7).
fn declared_length(request: &Request, actual: usize) -> laravel::Result<()> {
    let Some(raw) = request.header("oc-total-length") else {
        return Ok(());
    };
    let declared = raw.trim().parse::<i64>().ok().filter(|size| *size >= 0);
    if !declared.is_some_and(|declared| declared == actual as i64) {
        return Err(CompatError::BadRequest(format!(
            "OC-Total-Length ({raw}) khác độ dài thân request ({actual} byte)."
        ))
        .into());
    }
    Ok(())
}

/// Header `X-NC-WebDAV-Auto-Mkcol: 1` — đúng giá trị mà plugin `UploadAutoMkcolPlugin` kiểm.
fn auto_mkcol(request: &Request) -> bool {
    request
        .header("x-nc-webdav-auto-mkcol")
        .is_some_and(|value| value.trim() == "1")
}

/// `If-Match` của client so với etag hiện tại (không ngoặc kép): chấp nhận `*`, danh sách và
/// so sánh sau khi bỏ ngoặc kép của từng ứng viên.
fn etag_matches(header: &str, etag: &str) -> bool {
    let header = header.trim();
    header == "*"
        || header.split(',').any(|candidate| {
            let candidate = candidate.trim();
            let candidate = candidate.strip_prefix("W/").unwrap_or(candidate);
            candidate.trim_matches('"') == etag
        })
}

// ----------------------------------------------------------------- tra cứu

/// Folder sống cùng tên trong `folder_id` — như `paths::child_folder` (đó là hàm riêng tư).
async fn alive_folder(folder_id: u64, name: &str) -> laravel::Result<Option<Folder>> {
    Folder::query()
        .filter(Folder::deleted_at.is_null() & Folder::folder_id.eq(folder_id) & Folder::name.eq(name))
        .first()
        .await
}

/// File sống không phải `link` cùng tên — như `paths::child_file`: link không hiện trong DAV
/// nên không chặn tên của một thư mục.
async fn blocking_file(folder_id: u64, name: &str) -> laravel::Result<Option<File>> {
    File::query()
        .filter(
            File::deleted_at.is_null()
                & File::folder_id.eq(folder_id)
                & File::name.eq(name)
                & File::file_type.ne("link"),
        )
        .first()
        .await
}

/// Mọi file sống cùng tên, kể cả `link` (link vẫn chiếm unique `(folder_id, name)` của bảng
/// `files`, giống `SyncCommits::existing_named` của đường delta).
async fn named_file(folder_id: u64, name: &str) -> laravel::Result<Option<File>> {
    File::query()
        .filter(File::deleted_at.is_null() & File::folder_id.eq(folder_id) & File::name.eq(name))
        .first()
        .await
}

async fn trashed_file(folder_id: u64, name: &str) -> laravel::Result<Option<File>> {
    File::query()
        .filter(File::deleted_at.is_not_null() & File::folder_id.eq(folder_id) & File::name.eq(name))
        .first()
        .await
}

async fn trashed_folder(folder_id: u64, name: &str) -> laravel::Result<Option<Folder>> {
    Folder::query()
        .filter(Folder::deleted_at.is_not_null() & Folder::folder_id.eq(folder_id) & Folder::name.eq(name))
        .first()
        .await
}

// ----------------------------------------------------------------- ánh xạ lỗi

/// Giới hạn phiên bản mỗi file (`FILE_VERSIONS_LIMIT`), như `uploads::complete` đọc.
fn versions_limit() -> usize {
    laravel::config().section::<UploadConfig>().max_file_versions
}

/// `UploadError` → lỗi DAV, cùng mã HTTP với đường API (`uploads::upload_error_response`).
fn upload_error(error: UploadError) -> laravel::Error {
    match error {
        UploadError::NotFound | UploadError::FolderNotFound => paths::not_found().into(),
        UploadError::Invalid(message) => CompatError::BadRequest(message).into(),
        UploadError::NotActive(message) => CompatError::Conflict(message).into(),
        UploadError::QuotaExceeded(_) => CompatError::InsufficientStorage.into(),
        UploadError::MissingParts(_) | UploadError::SizeMismatch { .. } => {
            CompatError::BadRequest("Các phần tải lên không đủ hoặc lệch kích thước.".to_string()).into()
        }
        UploadError::ReplaceTooLarge => {
            CompatError::TooLarge("Tập tin quá lớn để ghi đè tập tin đã có.".to_string()).into()
        }
        UploadError::Version(error) => version_error(error),
        UploadError::Storage(error) => storage_error(error),
        UploadError::Db(error) => error,
    }
}

/// `VersionError` → lỗi DAV, cùng mã HTTP với đường API (`files::version_error_response`).
fn version_error(error: VersionError) -> laravel::Error {
    match error {
        VersionError::NotFound => paths::not_found().into(),
        VersionError::NoContent => {
            CompatError::BadRequest("Tập tin này không có nội dung để lưu phiên bản.".to_string()).into()
        }
        VersionError::QuotaExceeded(_) => CompatError::InsufficientStorage.into(),
        VersionError::HashMismatch => {
            CompatError::Conflict("Nội dung phiên bản không còn khớp với mã băm đã lưu.".to_string()).into()
        }
        VersionError::Storage(error) => storage_error(error),
        VersionError::Db(error) => error,
    }
}

/// Lỗi disk → 507 khi hết chỗ (đúng nghĩa WebDAV), 503 khi disk không ghi được, còn lại đi tiếp.
fn storage_error(error: StorageError) -> laravel::Error {
    match error {
        StorageError::InsufficientSpace { .. } => CompatError::InsufficientStorage.into(),
        StorageError::Other(inner) => inner,
        other => laravel::Error::new(503, other),
    }
}
