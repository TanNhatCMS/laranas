//! Handler File request (Req 14.4, 14.5, 14.7, 14.8): tao link (can dang
//! nhap, admin folder hoac admin toan cuc) va tai len cong khai bang token.
//! Upload cong khai KHONG nhan folder tu client: folder luon la folder gan
//! voi link.
use laravel::auth::Authenticated;
use laravel::db::{self};
use laravel::http::UploadedFile;
use laravel::model::create;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::http::handlers::files::guess_mime;
use crate::http::handlers::share_links::parse_expiry;
use crate::http::{respond, validate};
use crate::jobs::{ContentIndexJob, ThumbnailJob};
use crate::models::{File, Folder, User};
use crate::services::activity_log::{ACTION_CREATED, ACTION_SHARED, ActivityLogService};
use crate::services::changes::{ChangeAction, Changes};
use crate::services::file_disk;
use crate::services::file_requests::{CreateError, FileRequestService, UploadDecision, decide, is_expired};
use crate::services::messages;
use crate::services::quota::{self, QuotaService};
use crate::services::share_links::ShareableKind;

/// Thong diep chung cho token khong ton tai hoac folder dich khong con.
fn invalid_request_link() -> Response {
    respond::not_found("Liên kết yêu cầu tệp không tồn tại.")
}

/// POST /api/v1/file-requests/create — `{folder_id, expires_at?}`. Token tho
/// chi tra o day, mot lan duy nhat.
pub async fn create(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(folder_id) = validate::as_u64(&body, "folder_id") else {
        return Ok(respond::bad_request(messages::required("folder_id")));
    };
    let Ok(expires_at) = parse_expiry(&body) else {
        return Ok(respond::bad_request(messages::regex("expires_at")));
    };
    if !FileRequestService::can_create(user.id, folder_id).await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    match FileRequestService::create(user.id, folder_id, expires_at).await {
        Ok(created) => {
            ActivityLogService::record(
                Some(user.id),
                ACTION_SHARED,
                ShareableKind::Folder,
                folder_id,
                Some(json!({ "file_request_id": created.request.id })),
            )
            .await;
            Ok(respond::ok_msg(
                "Đã tạo liên kết yêu cầu tệp.",
                json!({
                    "id": created.request.id,
                    "folder_id": created.request.folder_id,
                    "expires_at": created.request.expires_at,
                    "created_by": created.request.created_by,
                    "created_at": created.request.created_at,
                    "token": created.token,
                }),
            ))
        }
        Err(CreateError::ExpiryInPast) => Ok(respond::bad_request("Thời điểm hết hạn phải ở tương lai.")),
        Err(CreateError::FolderNotFound) => Ok(respond::not_found(messages::not_found("thư mục"))),
        Err(CreateError::Db(err)) => Err(err),
    }
}

/// Body cua upload cong khai: chi `token` va `files[]`; khong co truong folder.
#[laravel::input]
#[validate(anyone)]
pub struct PublicUploadInput {
    token: Option<String>,
    #[serde(default)]
    files: Vec<UploadedFile>,
}

/// Ten chua trung trong folder: them hau to ` (n)` truoc phan mo rong.
async fn free_name_in_folder(folder_id: u64, wanted: &str) -> laravel::Result<String> {
    let (base, ext) = match wanted.rfind('.') {
        Some(i) if i > 0 => (&wanted[..i], &wanted[i..]),
        _ => (wanted, ""),
    };
    let mut candidate = wanted.to_string();
    let mut n = 1;
    loop {
        let taken = File::query()
            .filter(File::deleted_at.is_null() & File::name.eq(candidate.as_str()) & File::folder_id.eq(folder_id))
            .count()
            .await?
            > 0;
        if !taken {
            return Ok(candidate);
        }
        candidate = format!("{base} ({n}){ext}");
        n += 1;
    }
}

/// POST /api/v1/file-requests/upload — cong khai, multipart `token` +
/// `files[]`. Thu tu kiem tra: token (404) -> quota (413) -> het han (410)
/// -> loai file (400) -> ghi. File tao moi (khong ghi de), tinh quota cho
/// nguoi tao link hoac shared drive chua folder.
pub async fn upload(Valid(input): Valid<PublicUploadInput>) -> respond::ApiResult {
    let Some(token) = input.token.as_deref().filter(|t| !t.is_empty()) else {
        return Ok(invalid_request_link());
    };
    let Some(link) = FileRequestService::find_by_token(token).await? else {
        return Ok(invalid_request_link());
    };
    let folder_id = link.folder_id;
    if Folder::find_alive(folder_id).await?.is_none() {
        return Ok(invalid_request_link());
    }
    if input.files.is_empty() {
        return Ok(respond::bad_request(messages::required("files")));
    }

    let incoming = input.files.iter().fold(0i64, |acc, f| {
        acc.saturating_add(i64::try_from(f.size()).unwrap_or(i64::MAX))
    });
    let exceeded = QuotaService::check_upload_in(link.created_by, folder_id, incoming).await?;
    let now: Timestamp = laravel::now().into();
    match decide(exceeded.is_some(), is_expired(link.expires_at, now)) {
        UploadDecision::OverQuota => {
            let e = exceeded.expect("over quota implies exceeded");
            return Ok(respond::quota_exceeded(e.used_bytes, e.quota_bytes));
        }
        UploadDecision::Expired => {
            return Ok(respond::fail(410, "Liên kết yêu cầu tệp đã hết hạn."));
        }
        UploadDecision::Allow => {}
    }

    for upload in &input.files {
        if !crate::models::is_uploadable_mime(&guess_mime(upload)) {
            return Ok(respond::bad_request(
                "File chỉ chấp nhận các định dạng Hình ảnh, PDF, Word, Excel, Powerpoint",
            ));
        }
    }

    let owner_id = link.created_by;
    let mut files_json: Vec<Value> = Vec::new();
    for upload in &input.files {
        let mime = guess_mime(upload);
        let original = upload.client_name();
        let placed = match file_disk::store_new_upload(folder_id, upload, original).await {
            Ok(placed) => placed,
            Err(err) => return file_disk::reject(err),
        };
        let disk_id = placed.disk_id;
        let path = placed.path;
        let file_type = crate::models::determine_file_type(&mime);
        let name = free_name_in_folder(folder_id, original).await?;
        let size = upload.size().to_string();
        let size_bytes = quota::parse_size(0, &size);
        let file: File = db::transaction(async |_tx| {
            QuotaService::adjust_in(owner_id, folder_id, size_bytes).await?;
            create!(File {
                name: Some(name),
                path: Some(path),
                file_type: file_type.to_string(),
                size: size,
                folder_id: folder_id,
                user_id: owner_id,
                disk_id: disk_id,
            })
            .await
        })
        .await?;
        if file.file_type == "image" {
            ThumbnailJob::queue_for(file.id).await;
        }
        ContentIndexJob::queue_for(file.id).await;
        Changes::record_file(None, ChangeAction::Created, file.id, file.folder_id, None).await?;
        ActivityLogService::record(
            None,
            ACTION_CREATED,
            ShareableKind::File,
            file.id,
            Some(json!({ "via": "file_request", "file_request_id": link.id })),
        )
        .await;
        files_json.push(json!({ "id": file.id, "name": file.name, "size": file.size }));
    }
    Ok(respond::ok_msg("Đã tải tệp lên.", json!({ "files": files_json })))
}
