use base64::Engine;
use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::db::{self, col, values};
use laravel::http::{Streamed, UploadedFile};
use laravel::model::create;
use laravel::prelude::*;
use laravel::storage;
use laravel::stream::TryStreamExt;
use serde_json::json;

use crate::config::UploadConfig;
use crate::http::handlers::common::{base_version, check_folder_permission, claim_file, required_id};
use crate::http::{respond, serialize, validate};
use crate::jobs::{ContentIndexJob, ThumbnailJob};
use crate::models::{File, FileShortcut, Folder, User};
use crate::services::activity_log::{
    ACTION_CREATED, ACTION_DELETED, ACTION_DOWNLOADED, ACTION_MOVED, ACTION_RENAMED, ACTION_RESTORED, ACTION_UPDATED,
    ActivityLogService,
};
use crate::services::changes::{ChangeAction, Changes};
use crate::services::file_disk;
use crate::services::file_versions::{FileVersion, FileVersionService, VersionError};
use crate::services::quota::{self, QuotaService};
use crate::services::thumbnails::{ThumbnailImage, ThumbnailService};
use crate::services::{messages, storage as storage_service};

/// Body cua `POST /api/v1/file/upload` (multipart `files[]` hoac JSON link).
/// FE Angular gui `folder_id`, `type`, `path` (`'_'` khi upload file),
/// `name`, `files[]`. `#[laravel::input]` (khong `fills`) de
/// `request.parse()` doc duoc ca multipart lan JSON (requests.md:521:
/// `Vec<UploadedFile>` cho input `files[]` multiple).
#[laravel::input]
#[validate(authenticated)]
pub struct UploadInput {
    folder_id: Option<u64>,
    #[serde(rename = "type")]
    file_type: Option<String>,
    name: Option<String>,
    path: Option<String>,
    size: Option<String>,
    /// Optimistic lock khi upload ghi de file trung ten (409 neu lech).
    base_version: Option<i64>,
    #[serde(default)]
    files: Vec<UploadedFile>,
}

/// POST /api/v1/file — chi tiet mot file (khong co object `user`, co
/// `upload_by`). Quyen `read` tren folder cua file.
pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = required_id(&body) else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let Some(file) = File::find_alive(id).await? else {
        return Ok(respond::not_found("Không tìm thấy tập tin"));
    };
    if let Some(err) = check_folder_permission(&user, file.folder_id, "read", false).await? {
        return Ok(err);
    }
    let perms = file.file_permissions(&user).await?;
    let upload_by = file.upload_by_name().await?;
    Ok(respond::ok(json!({
        "file": serialize::file_json(&file, &perms, &upload_by),
    })))
}

/// Dong goi thumbnail (hoac icon thay the) thanh response anh. Dung chung cho
/// route xac thuc va route Share_Link.
pub fn thumbnail_response(image: ThumbnailImage) -> Response {
    let bytes = storage::Bytes::from(image.bytes);
    let cache = if image.placeholder {
        "private, no-cache"
    } else {
        "private, max-age=300"
    };
    Streamed::channel(async move |sender| {
        sender.send(bytes).await?;
        Ok(())
    })
    .content_type(image.content_type)
    .with_header("cache-control", cache)
    .into_response()
}

/// POST /api/v1/file/thumbnail — `{id}`. Cung kiem tra quyen voi file goc
/// (`read` tren folder cua file, Req 10.2): 404 khi file khong ton tai, 403
/// khi khong du quyen. Thumbnail thieu / loi / file SVG -> icon SVG theo loai
/// (Req 10.3).
pub async fn thumbnail(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let body = validate::body(&request).await;
    let Some(id) = required_id(&body) else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let Some(file) = File::find_alive(id).await? else {
        return Ok(respond::not_found("Không tìm thấy tập tin"));
    };
    if let Some(err) = check_folder_permission(&user, file.folder_id, "read", false).await? {
        return Ok(err);
    }
    Ok(thumbnail_response(ThumbnailService::load_or_placeholder(&file).await))
}

/// POST /api/v1/file/upload — upload nhieu file hoac tao link.
/// Tra `{message, data:{files}}` — KHONG co `success:true` (nhu goc).
///
/// LECH framework: `request.parse()` chi doc non-file input nen field
/// `files` luon rong — file bat buoc phai qua extractor `Valid<T>`
/// (requests.md: file chi co trong struct `Valid`, khong co API
/// `request.files()` rieng). Vi vay endpoint nay dung `Valid<UploadInput>`;
/// loi decode kieu scalar (vd `folder_id` khong phai so) tra 422 cua
/// framework thay vi 400 envelope; cac loi nghiep vu van tra 400 nhu cu.
/// `Valid` phai la argument cuoi cua handler.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    upload_config: Section<UploadConfig>,
    Valid(input): Valid<UploadInput>,
) -> respond::ApiResult {
    let input = input;

    // Validate nhu `rules()` goc: type bat buoc thuoc File::TYPE,
    // folder_id bat buoc + ton tai.
    let Some(file_type) = input.file_type.as_deref() else {
        return Ok(respond::bad_request(messages::required("type")));
    };
    if !crate::models::TYPES.contains(&file_type) {
        return Ok(respond::bad_request(messages::in_list("Type")));
    }
    let Some(folder_id) = input.folder_id else {
        return Ok(respond::bad_request(messages::required("folder")));
    };
    if Folder::find_alive(folder_id).await?.is_none() {
        return Ok(respond::bad_request(messages::exists("Folder")));
    }
    // Upload file trung ten trong folder = thay the co phien ban (Req 11.9);
    // chi tao link moi phai giu rule ten duy nhat.
    if input.files.is_empty()
        && let Some(name) = input.name.as_deref()
        && File::query()
            .filter(File::deleted_at.is_null() & File::name.eq(name) & File::folder_id.eq(folder_id))
            .count()
            .await?
            > 0
    {
        return Ok(respond::bad_request(messages::unique("Name")));
    }

    if let Some(err) = check_folder_permission(&user, folder_id, "create", false).await? {
        return Ok(err);
    }
    if !user.has_role("admin").await? && !user.has_permission_to(&format!("Folder.{folder_id}.create")).await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }

    let has_files = !input.files.is_empty();
    let has_path = input.path.as_deref().is_some_and(|p| !p.is_empty() && p != "_");
    if !has_files && !has_path {
        return Ok(respond::bad_request(messages::required("File or path")));
    }

    // Quota (Req 8.3): kiem tra TRUOC khi ghi bat ky noi dung nao.
    let incoming: i64 = if has_files {
        input.files.iter().fold(0i64, |acc, f| {
            acc.saturating_add(i64::try_from(f.size()).unwrap_or(i64::MAX))
        })
    } else {
        quota::parse_size(0, input.size.as_deref().unwrap_or("0"))
    };
    if let Some(exceeded) = QuotaService::check_upload_in(user.id, folder_id, incoming).await? {
        return Ok(respond::quota_exceeded(exceeded.used_bytes, exceeded.quota_bytes));
    }

    let mut files_json = Vec::new();

    if has_files {
        for upload in &input.files {
            let mime = guess_mime(upload);
            // MIME check TRUOC khi ghi disk (lech nho so voi goc: goc ghi
            // file roi moi check MIME nen file bi tu choi van nam lai
            // trong storage; ban nay khong de lai object mo coi).
            if !crate::models::is_uploadable_mime(&mime) {
                return Ok(respond::bad_request(
                    "File chỉ chấp nhận các định dạng Hình ảnh, PDF, Word, Excel, Powerpoint",
                ));
            }
            let original = upload.client_name();

            // Trung ten trong folder dich -> thay the noi dung, giu ban cu
            // thanh File_Version (Req 7.1, 11.9). Can quyen sua tren folder.
            let target_name = input.name.as_deref().unwrap_or(original);
            if let Some(existing) = File::query()
                .filter(File::deleted_at.is_null() & File::name.eq(target_name) & File::folder_id.eq(folder_id))
                .first()
                .await?
            {
                if let Some(err) = check_folder_permission(&user, folder_id, "update", false).await? {
                    return Ok(err);
                }
                if !user.has_role("admin").await?
                    && !user.has_permission_to(&format!("Folder.{folder_id}.update")).await?
                {
                    return Ok(respond::forbidden(messages::permission_denied()));
                }
                if let Err(conflict) = claim_file(existing.id, input.base_version).await? {
                    return Ok(conflict);
                }
                match Box::pin(replace_uploaded_file(
                    &user,
                    &existing,
                    upload,
                    upload_config.max_file_versions,
                ))
                .await?
                {
                    Ok(replaced) => files_json.push(replaced),
                    Err(resp) => return Ok(resp),
                }
                continue;
            }

            match Box::pin(store_new_uploaded_file(
                &user,
                folder_id,
                upload,
                original,
                &mime,
                input.name.as_deref(),
            ))
            .await?
            {
                Ok(created) => files_json.push(created),
                Err(resp) => return Ok(resp),
            }
        }
    } else {
        // Tao link: path phai la URL hop le, type='link'.
        let path = input.path.clone().unwrap();
        if !validate::is_valid_url(&path) {
            return Ok(respond::bad_request(messages::invalid_type(
                "Path",
                "URL (https://domain.com)",
            )));
        }
        let Some(name) = input.name.clone() else {
            return Ok(respond::bad_request(messages::required("Name")));
        };
        let size = quota::parse_size(0, input.size.as_deref().unwrap_or("0"));
        let user_id = user.id;
        let file: File = db::transaction(async |_tx| {
            QuotaService::adjust_in(user_id, folder_id, size).await?;
            create!(File {
                name: Some(name),
                path: Some(path),
                file_type: "link".to_string(),
                size: size,
                folder_id: folder_id,
                user_id: user_id,
            })
            .await
        })
        .await?;
        ActivityLogService::record_file(&user, ACTION_CREATED, file.id, None).await;
        Changes::record_file(Some(user.id), ChangeAction::Created, file.id, file.folder_id, None).await?;
        let perms = file.file_permissions(&user).await?;
        files_json.push(serialize::file_json(&file, &perms, &user.name));
    }

    Ok(respond::message_with_data(
        "Tải lên thành công!",
        json!({ "files": files_json }),
    ))
}

async fn replace_uploaded_file(
    user: &User,
    existing: &File,
    upload: &laravel::http::UploadedFile,
    max_file_versions: usize,
) -> laravel::Result<Result<serde_json::Value, Response>> {
    let bytes = upload.bytes().await?;
    let replaced = match FileVersionService::replace(existing, bytes.into(), user.id, max_file_versions).await {
        Ok(file) => file,
        Err(err) => return Ok(Err(version_error_response(err)?)),
    };
    Changes::record_file(
        Some(user.id),
        ChangeAction::Updated,
        replaced.id,
        replaced.folder_id,
        None,
    )
    .await?;
    if replaced.file_type == "image" {
        ThumbnailJob::queue_for(replaced.id).await;
    }
    ContentIndexJob::queue_for(replaced.id).await;
    ActivityLogService::record_file(user, ACTION_UPDATED, replaced.id, None).await;
    let perms = replaced.file_permissions(user).await?;
    let upload_by = replaced.upload_by_name().await?;
    Ok(Ok(serialize::file_json(&replaced, &perms, &upload_by)))
}

async fn store_new_uploaded_file(
    user: &User,
    folder_id: u64,
    upload: &laravel::http::UploadedFile,
    original: &str,
    mime: &str,
    custom_name: Option<&str>,
) -> laravel::Result<Result<serde_json::Value, Response>> {
    let placed = match file_disk::store_new_upload(folder_id, upload, original).await {
        Ok(placed) => placed,
        Err(err) => return Ok(Err(file_disk::reject(err)?)),
    };
    let disk_id = placed.disk_id;
    let stored_name = placed.stored_name;
    let path = placed.path;
    let file_type = crate::models::determine_file_type(mime);
    let name = custom_name.map(str::to_string).unwrap_or(stored_name);
    let size = i64::try_from(upload.size()).unwrap_or(i64::MAX);
    let user_id = user.id;
    let file: File = db::transaction(async |_tx| {
        QuotaService::adjust_in(user_id, folder_id, size).await?;
        create!(File {
            name: Some(name),
            path: Some(path),
            file_type: file_type.to_string(),
            size: size,
            folder_id: folder_id,
            user_id: user_id,
            disk_id: disk_id,
        })
        .await
    })
    .await?;
    // Thumbnail (Req 10.1, 10.3): queue sau khi transaction commit;
    // loi chi duoc ghi log, khong lam hong upload.
    if file.file_type == "image" {
        ThumbnailJob::queue_for(file.id).await;
    }
    ContentIndexJob::queue_for(file.id).await;
    ActivityLogService::record_file(user, ACTION_CREATED, file.id, None).await;
    Changes::record_file(Some(user.id), ChangeAction::Created, file.id, file.folder_id, None).await?;
    let perms = file.file_permissions(user).await?;
    Ok(Ok(serialize::file_json(&file, &perms, &user.name)))
}

/// MIME that: `content_type()` doc tu magic bytes; neu khong nhan ra thi
/// doan theo duoi file (vd `.txt` khong co magic bytes).
pub(crate) fn guess_mime(upload: &UploadedFile) -> String {
    if let Some(mime) = upload.content_type() {
        return mime.to_string();
    }
    let ext = upload.client_name().rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg".to_string(),
        "png" => "image/png".to_string(),
        "gif" => "image/gif".to_string(),
        "bmp" => "image/bmp".to_string(),
        "svg" => "image/svg+xml".to_string(),
        "webp" => "image/webp".to_string(),
        "pdf" => "application/pdf".to_string(),
        "doc" => "application/msword".to_string(),
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document".to_string(),
        "xls" => "application/vnd.ms-excel".to_string(),
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string(),
        "ppt" => "application/vnd.ms-powerpoint".to_string(),
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation".to_string(),
        "zip" => "application/zip".to_string(),
        "7z" => "application/x-7z-compressed".to_string(),
        "tar" => "application/x-tar".to_string(),
        "gz" => "application/x-gzip".to_string(),
        _ => "application/octet-stream".to_string(),
    }
}

/// Doi ten / folder / URL cua link va tang version trong mot transaction. `Err(response)`: file da
/// doi o noi khac (409) hoac drive nhan, nguoi tai len het cho (413), chua ghi gi.
async fn apply_update(
    checked: &File,
    folder_id: u64,
    name: &str,
    link: Option<&str>,
    base: Option<i64>,
) -> laravel::Result<Result<(), Response>> {
    let id = checked.id;
    // Chay lai khi deadlock: chuyen cheo giua hai drive, hoac ghi noi dung cung file, khoa cac hang
    // quota va `files` theo thu tu khac nhau.
    db::transaction_with_attempts(3, async |_tx| {
        // Giu khoa hang: hai lan chuyen cung file khong cung tru dung luong cua folder cu.
        let Some(file) = File::query()
            .filter(File::id.eq(id) & File::deleted_at.is_null())
            .lock_for_update()
            .first()
            .await?
        else {
            return Ok(Err(respond::bad_request(messages::exists("File"))));
        };
        // Quyen da kiem tra tren folder cu: file vua bi chuyen di thi khong ap dung nua.
        if file.folder_id != checked.folder_id || base.is_some_and(|base| base != file.version) {
            return Ok(Err(respond::version_conflict(file.version)));
        }
        if let Some(refused) = QuotaService::move_file(&file, folder_id, name).await? {
            return Ok(Err(respond::move_refused(refused)));
        }
        if let Some(link) = link {
            db::table("files")
                .filter(col("id").eq(id))
                .update(values! { path: link.to_string() })
                .await?;
        }
        Ok(claim_file(id, None).await?.map(drop))
    })
    .await
}

/// POST /api/v1/file/update — doi ten / doi folder / doi path (link).
pub async fn update(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = required_id(&body) else {
        return Ok(respond::bad_request(messages::required("file")));
    };
    let Some(file) = File::find_alive(id).await? else {
        return Ok(respond::bad_request(messages::exists("File")));
    };
    if let Some(err) = check_folder_permission(&user, file.folder_id, "update", false).await? {
        return Ok(err);
    }

    let old_name = file.name.clone();
    let old_folder = file.folder_id;
    // Chuyen sang folder khac: check quyen `update` tren ca folder moi.
    let target_folder = validate::as_u64(&body, "folder_id").unwrap_or(file.folder_id);
    if target_folder != file.folder_id {
        if let Some(err) = check_folder_permission(&user, target_folder, "update", false).await? {
            return Ok(err);
        }
        if !user.has_role("admin").await?
            && !user
                .has_permission_to(&format!("Folder.{target_folder}.update"))
                .await?
        {
            return Ok(respond::forbidden(messages::permission_denied()));
        }
    }

    let Some(name) = validate::as_str(&body, "name") else {
        return Ok(respond::bad_request(messages::required("Name")));
    };
    if name.trim().is_empty() {
        return Ok(respond::bad_request(messages::required("Name")));
    }
    if File::query()
        .filter(File::deleted_at.is_null() & File::id.ne(id) & File::folder_id.eq(target_folder) & File::name.eq(name))
        .count()
        .await?
        > 0
    {
        return Ok(respond::bad_request(messages::unique("Name")));
    }
    // `path` cua file thuong la khoa object: client doi duoc thi doc duoc file cua nguoi khac.
    let link = validate::as_str(&body, "path").filter(|_| file.file_type == "link");
    if let Some(path) = link
        && !validate::is_valid_url(path)
    {
        return Ok(respond::bad_request(messages::invalid_type(
            "Path",
            "URL (https://domain.com)",
        )));
    }
    if let Err(refused) = Box::pin(apply_update(&file, target_folder, name, link, base_version(&body))).await? {
        return Ok(refused);
    }

    let file = File::find_alive(id).await?.unwrap();
    if file.name != old_name {
        let props = json!({ "old_name": old_name, "new_name": file.name });
        ActivityLogService::record_file(&user, ACTION_RENAMED, id, Some(props)).await;
    }
    if target_folder != old_folder {
        let props = json!({ "from_folder_id": old_folder, "to_folder_id": target_folder });
        ActivityLogService::record_file(&user, ACTION_MOVED, id, Some(props)).await;
    }
    let (action, previous) = if target_folder != old_folder {
        (ChangeAction::Moved, Some(old_folder))
    } else if file.name != old_name {
        (ChangeAction::Renamed, None)
    } else {
        (ChangeAction::Updated, None)
    };
    Changes::record_file(Some(user.id), action, id, target_folder, previous).await?;
    let perms = file.file_permissions(&user).await?;
    let upload_by = file.upload_by_name().await?;
    Ok(respond::message_with_data(
        "Tập tin đã được cập nhật!",
        json!({ "file": serialize::file_json(&file, &perms, &upload_by) }),
    ))
}

/// POST /api/v1/file/delete — 2 tang: chua xoa mem -> soft-delete; da xoa mem
/// -> forceDelete + xoa object storage.
pub async fn destroy(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = required_id(&body) else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let Some(mut file) = File::find_with_trashed(id).await? else {
        return Ok(respond::not_found("Không tìm thấy tập tin"));
    };
    if let Some(err) = check_folder_permission(&user, file.folder_id, "delete", false).await? {
        return Ok(err);
    }

    if file.is_trashed() {
        if file.file_type != "link"
            && let Err(err) = file_disk::ensure_online(&file).await
        {
            return file_disk::reject(err);
        }
        let file_type = file.file_type.clone();
        let version_paths = db::transaction(async |_tx| {
            QuotaService::release_file(&file).await?;
            let paths = FileVersionService::detach_all_on(&file).await?;
            ThumbnailService::forget_media(&[file.id]).await?;
            file.force_delete().await?;
            Ok(paths)
        })
        .await?;
        FileVersionService::delete_objects_of(&version_paths).await;
        ThumbnailService::delete(file.id).await;
        ActivityLogService::record_file(&user, ACTION_DELETED, file.id, Some(json!({ "permanent": true }))).await;
        Changes::record_file(Some(user.id), ChangeAction::Deleted, file.id, file.folder_id, None).await?;
        if file_type != "link" && file.path.is_some() {
            storage_service::delete_object_for_file(&file).await?;
        }
    } else {
        file.version = match claim_file(file.id, base_version(&body)).await? {
            Ok(version) => version,
            Err(conflict) => return Ok(conflict),
        };
        file.soft_delete().await?;
        ActivityLogService::record_file(&user, ACTION_DELETED, file.id, None).await;
        Changes::record_file(Some(user.id), ChangeAction::Trashed, file.id, file.folder_id, None).await?;
    }

    let perms = file.file_permissions(&user).await?;
    let upload_by = file.upload_by_name().await?;
    Ok(respond::message_with_data(
        "Đã xóa thành công!",
        json!({ "file": serialize::file_json(&file, &perms, &upload_by) }),
    ))
}

/// POST /api/v1/file/restore — khoi phuc file. Quyen `delete` (nhu goc).
pub async fn restore(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = required_id(&body) else {
        return Ok(respond::bad_request(messages::required("file")));
    };
    let Some(mut file) = File::find_with_trashed(id).await? else {
        return Ok(respond::not_found("Không tìm thấy tập tin"));
    };
    if let Some(err) = check_folder_permission(&user, file.folder_id, "delete", false).await? {
        return Ok(err);
    }
    if !user.has_role("admin").await?
        && !user
            .has_permission_to(&format!("Folder.{}.delete", file.folder_id))
            .await?
    {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    file.version = match claim_file(file.id, base_version(&body)).await? {
        Ok(version) => version,
        Err(conflict) => return Ok(conflict),
    };
    file.restore().await?;
    ActivityLogService::record_file(&user, ACTION_RESTORED, file.id, None).await;
    Changes::record_file(Some(user.id), ChangeAction::Restored, file.id, file.folder_id, None).await?;
    let perms = file.file_permissions(&user).await?;
    let upload_by = file.upload_by_name().await?;
    Ok(respond::ok_msg(
        "Đã khôi phục tập tin!",
        json!({ "file": serialize::file_json(&file, &perms, &upload_by) }),
    ))
}

/// POST /api/v1/file/delete-permanently — forceDelete + xoa object storage.
pub async fn delete_permanently(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = required_id(&body) else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let Some(file) = File::find_with_trashed(id).await? else {
        return Ok(respond::not_found("File not found"));
    };
    if let Some(err) = check_folder_permission(&user, file.folder_id, "delete", false).await? {
        return Ok(err);
    }
    if file.file_type != "link"
        && let Err(err) = file_disk::ensure_online(&file).await
    {
        return file_disk::reject(err);
    }
    let file_type = file.file_type.clone();
    let perms = file.file_permissions(&user).await?;
    let upload_by = file.upload_by_name().await?;
    let value = serialize::file_json(&file, &perms, &upload_by);
    let version_paths = db::transaction(async |_tx| {
        QuotaService::release_file(&file).await?;
        let paths = FileVersionService::detach_all_on(&file).await?;
        ThumbnailService::forget_media(&[file.id]).await?;
        file.force_delete().await?;
        Ok(paths)
    })
    .await?;
    FileVersionService::delete_objects_of(&version_paths).await;
    ThumbnailService::delete(file.id).await;
    ActivityLogService::record_file(&user, ACTION_DELETED, file.id, Some(json!({ "permanent": true }))).await;
    Changes::record_file(Some(user.id), ChangeAction::Deleted, file.id, file.folder_id, None).await?;
    if file_type != "link" && file.path.is_some() {
        storage_service::delete_object_for_file(&file).await?;
    }
    Ok(respond::message_with_data("File deleted!", json!({ "file": value })))
}

/// POST /api/v1/getfile — `{id}` hoac `{path}`: URL ky tam thoi (mac dinh 3 phut) de xem/tai file.
/// `path` chi tim duoc tep nam thang trong `files/`; tep index tu o dia can `id`.
/// Khong thay file -> 200 `{success:false}` (giu nhu goc).
pub async fn get_file_url(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let id = validate::as_u64(&body, "id");
    let raw_path = validate::as_str(&body, "path");
    if id.is_none() && raw_path.is_none() {
        return Ok(respond::bad_request(messages::required("path")));
    }
    let basename = raw_path.and_then(|path| path.rsplit('/').next()).unwrap_or_default();
    let found = match id {
        Some(id) => File::find(id)
            .await?
            .filter(|file| file.file_type != "link" && file.path.is_some()),
        None => find_by_path(format!("files/{basename}")).await?,
    };
    let Some(file) = found else {
        return Ok(Json(json!({ "success": false, "message": "Không tìm thấy tập tin này!" })).into_response());
    };
    if let Some(err) = content_access_denied(&user, &file).await? {
        return Ok(err);
    }

    let exp_minutes = validate::as_i64(&body, "exp").unwrap_or(3);
    if id.is_some() {
        let url = storage_service::temporary_file_url_by_id(file.id, exp_minutes)?;
        ActivityLogService::record_file(&user, ACTION_DOWNLOADED, file.id, None).await;
        return Ok(respond::ok(json!({ "url": url })));
    }
    // Goc (PHP + Angular): getfile nhan basename (`dot.png`), khong phai
    // full path (`files/dot.png`); viewFile ben kia prepend `files/`.
    // Encode basename de ca hai kieu goi deu dung.
    let encoded = base64::engine::general_purpose::STANDARD.encode(basename);
    let url = storage_service::temporary_file_url(&encoded, exp_minutes)?;
    ActivityLogService::record_file(&user, ACTION_DOWNLOADED, file.id, None).await;
    Ok(respond::ok(json!({ "url": url })))
}

/// Quyen doc noi dung file (`getfile`, xem truoc Office): quyen `read` tren folder, va user
/// khong phai admin con phai co role tren chinh folder chua file. `None` = duoc doc.
pub async fn content_access_denied(user: &User, file: &File) -> laravel::Result<Option<Response>> {
    if let Some(err) = check_folder_permission(user, file.folder_id, "read", false).await? {
        return Ok(Some(err));
    }
    if !user.has_role("admin").await? {
        let role_folder_ids: Vec<u64> = user
            .role_names()
            .await?
            .iter()
            .filter_map(|role| {
                let parts: Vec<&str> = role.split('.').collect();
                if parts.len() >= 2 && parts[0] == "Folder" {
                    parts[1].parse::<u64>().ok()
                } else {
                    None
                }
            })
            .collect();
        if !role_folder_ids.contains(&file.folder_id) {
            return Ok(Some(respond::forbidden(messages::permission_denied())));
        }
    }
    Ok(None)
}

/// Hai o dia co the cung co mot duong dan: file cu nhat thang, o ca `getfile` lan `/view`.
async fn find_by_path(path: String) -> laravel::Result<Option<File>> {
    File::query()
        .filter(File::path.eq(path))
        .order_by(File::id)
        .first()
        .await
}

/// GET /view/{path} — tra file qua Disk da cau hinh (local/S3).
/// Sai chu ky -> 401 (nhu goc `abort(401)`); khong co file -> 404.
pub async fn view_file(Params(path): Params<String>, request: Request) -> laravel::Result<Response> {
    if !request.has_valid_signature() {
        return Ok(respond::fail(401, "Chữ ký không hợp lệ.").into_response());
    }
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(&path)
        .map_err(|_| laravel::abort(404))?;
    let decoded = String::from_utf8(decoded).map_err(|_| laravel::abort(404))?;
    let storage_path = format!("files/{decoded}");

    // Duong dan la duy nhat tren moi disk; file chua co hang (hoac file cu) doc o Default_Disk.
    let disk_id = find_by_path(storage_path.clone()).await?.and_then(|file| file.disk_id);
    let filename = decoded.rsplit('/').next().unwrap_or(&decoded);
    let disposition = format!("filename={filename}");
    stream_object(disk_id, storage_path, disposition).await
}

/// GET /view/file/{id} — nhu `view_file`, tim file theo id nen dung cho moi duong dan tren moi o.
pub async fn view_file_by_id(Params(id): Params<u64>, request: Request) -> laravel::Result<Response> {
    if !request.has_valid_signature() {
        return Ok(respond::fail(401, "Chữ ký không hợp lệ.").into_response());
    }
    let file = File::find(id).await?.filter(|file| file.file_type != "link");
    let Some((file, path)) = file.and_then(|file| file.path.clone().map(|path| (file, path))) else {
        return Ok(respond::not_found("Không tìm thấy tập tin").into_response());
    };
    let name = file.name.unwrap_or_else(|| "file".to_string());
    // Ten tren NAS co the co dau `;`, `"`...: gui dang ma hoa (RFC 5987).
    let filename = name.replace(|c: char| !c.is_ascii_alphanumeric() && !"._-".contains(c), "_");
    let encoded: String = name.bytes().map(|byte| format!("%{byte:02X}")).collect();
    let disposition = format!("inline; filename=\"{filename}\"; filename*=UTF-8''{encoded}");
    stream_object(file.disk_id, path, disposition).await
}

async fn stream_object(disk_id: Option<u64>, storage_path: String, disposition: String) -> laravel::Result<Response> {
    let disk = match file_disk::disk_for(disk_id).await {
        Ok(disk) => disk,
        Err(err) => return file_disk::reject(err),
    };
    // File thieu la `Ok(false)`; `Err` la backend hong (S3 khong ket noi duoc...) -> 503, khong 500.
    match disk.exists(&storage_path).await {
        Ok(true) => {}
        Ok(false) => return Ok(respond::not_found("Không tìm thấy tập tin").into_response()),
        Err(err) => return storage_unreachable(&storage_path, err),
    }
    let mime = disk
        .mime_type(&storage_path)
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| "application/octet-stream".to_string());
    let mut file = match disk.read_stream(&storage_path).await {
        Ok(file) => file,
        Err(err) => return storage_unreachable(&storage_path, err),
    };
    let streamed = Streamed::channel(async move |sender| {
        while let Some(chunk) = file.stream.try_next().await? {
            sender.send(chunk).await?;
        }
        Ok(())
    })
    .content_type(mime)
    .with_header("content-disposition", disposition);
    Ok(streamed.into_response())
}

fn storage_unreachable(path: &str, err: laravel::Error) -> laravel::Result<Response> {
    tracing::warn!(path, error = %err, "storage backend unreachable");
    file_disk::reject(storage_service::StorageError::Offline)
}

/// POST /api/v1/file/set-shortcut — them/xoa file khoi shortcut.
pub async fn set_shortcut(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(file_id) = validate::as_u64(&body, "file_id") else {
        return Ok(respond::bad_request(messages::required("file id")));
    };
    let Some(shortcut) = validate::as_bool(&body, "shortcut") else {
        return Ok(respond::bad_request(messages::required("shortcut")));
    };
    let Some(file) = File::find_alive(file_id).await? else {
        return Ok(respond::not_found(messages::not_found("File")));
    };

    if shortcut {
        let exists = FileShortcut::query()
            .filter(FileShortcut::file_id.eq(file.id) & FileShortcut::user_id.eq(user.id))
            .count()
            .await?
            > 0;
        if exists {
            return Ok(respond::fail(400, messages::unique("File shortcut")));
        }
        let _: FileShortcut = create!(FileShortcut {
            file_id: file.id,
            user_id: user.id,
        })
        .await?;
    } else {
        let exists = FileShortcut::query()
            .filter(FileShortcut::file_id.eq(file.id) & FileShortcut::user_id.eq(user.id))
            .count()
            .await?
            > 0;
        if !exists {
            return Ok(respond::not_found(messages::not_found("File shortcut")));
        }
        db::table("file_shortcuts")
            .filter(col("file_id").eq(file.id) & col("user_id").eq(user.id))
            .delete()
            .await?;
    }

    let message = if shortcut {
        messages::set_to_shortcut("tập tin")
    } else {
        messages::set_to_not_shortcut("tập tin")
    };
    Ok(Json(json!({ "message": message, "success": true })).into_response())
}

/// Anh xa loi `FileVersionService` sang response (Req 7.6, 8.3).
fn version_error_response(err: VersionError) -> laravel::Result<Response> {
    match err {
        VersionError::NotFound => Ok(respond::not_found(messages::not_found("Tập tin hoặc phiên bản"))),
        VersionError::NoContent => Ok(respond::bad_request(messages::unique("Name"))),
        VersionError::QuotaExceeded(exceeded) => Ok(respond::quota_exceeded(exceeded.used_bytes, exceeded.quota_bytes)),
        VersionError::HashMismatch => Ok(respond::fail(
            409,
            "Nội dung phiên bản không còn khớp với mã băm đã lưu.",
        )),
        VersionError::Storage(err) => file_disk::reject(err),
        VersionError::Db(err) => Err(err),
    }
}

async fn version_json(version: &FileVersion) -> laravel::Result<serde_json::Value> {
    let created_by_name = match User::find(version.created_by).await? {
        Some(creator) => creator.name,
        None => String::new(),
    };
    Ok(json!({
        "id": version.id,
        "file_id": version.file_id,
        "version_number": version.version_number,
        "size": version.size,
        "content_hash": version.content_hash,
        "created_by": version.created_by,
        "created_by_name": created_by_name,
        "created_at": version.created_at,
    }))
}

/// POST /api/v1/file/versions — `{id}`. Phien ban cua file, version_number
/// giam dan (Req 7.5). File khong co -> 404, khong du quyen `read` -> 403
/// (Req 7.6).
pub async fn versions(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = required_id(&body) else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let Some(file) = File::find_alive(id).await? else {
        return Ok(respond::not_found("Không tìm thấy tập tin"));
    };
    if let Some(err) = check_folder_permission(&user, file.folder_id, "read", false).await? {
        return Ok(err);
    }
    let mut items = Vec::new();
    for version in FileVersionService::list(file.id).await? {
        items.push(version_json(&version).await?);
    }
    Ok(respond::ok(json!({ "versions": items })))
}

/// POST /api/v1/file/versions/restore — `{id, version_number}`. Can quyen sua
/// (`update`) tren folder cua file (Req 7.4, 7.6).
pub async fn restore_version(
    Authenticated(user): Authenticated<User>,
    upload_config: Section<UploadConfig>,
    request: Request,
) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = required_id(&body) else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let Some(version_number) = validate::as_i64(&body, "version_number") else {
        return Ok(respond::bad_request(messages::required("version_number")));
    };
    let Some(file) = File::find_alive(id).await? else {
        return Ok(respond::not_found("Không tìm thấy tập tin"));
    };
    if let Some(err) = check_folder_permission(&user, file.folder_id, "update", false).await? {
        return Ok(err);
    }
    if let Err(conflict) = claim_file(file.id, base_version(&body)).await? {
        return Ok(conflict);
    }
    let restored =
        match FileVersionService::restore(&file, version_number, user.id, upload_config.max_file_versions).await {
            Ok(file) => file,
            Err(err) => return version_error_response(err),
        };
    Changes::record_file(
        Some(user.id),
        ChangeAction::Updated,
        restored.id,
        restored.folder_id,
        None,
    )
    .await?;
    let perms = restored.file_permissions(&user).await?;
    let upload_by = restored.upload_by_name().await?;
    Ok(respond::ok_msg(
        "Đã khôi phục phiên bản!",
        json!({ "file": serialize::file_json(&restored, &perms, &upload_by) }),
    ))
}
